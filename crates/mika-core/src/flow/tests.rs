use super::*;
use crate::{flow_check::*, storage::Db};
use serde_json::json;
use std::collections::BTreeSet;

fn draft() -> FlowV1 {
    serde_json::from_value(json!({
      "v":1,"name":"Отчёт","phrase":"Собери отчёт","first":"s1","no_search":true,
      "params":[{"id":"p1","name":"Месяц","kind":"month","preset":"3"},{"id":"p2","name":"Файлы","kind":"files","preset":null}],
      "nodes":[
       {"id":"s1","label":"","op":{"kind":"check","input":"p2","test":"available"},"next":"s2","fallback":"s3"},
       {"id":"s2","label":"","op":{"kind":"do","job":"report","args":["p2","p1"]},"next":"end","fallback":"stop"},
       {"id":"s3","label":"","op":{"kind":"ask","input":"p2"},"next":"s2","fallback":"stop"}
      ]
    })).unwrap()
}
fn mutate(f: &mut FlowV1, id: usize, op: serde_json::Value) {
    f.nodes[id].op = serde_json::from_value(op).unwrap();
}
#[test]
fn flow_rejects_unbounded_cycle() {
    let mut f = draft();
    let checked = validate_flow(&f).unwrap();
    assert_eq!(checked.cost(), 3);
    f.nodes[2].next = "s1".into();
    let e = validate_flow(&f).unwrap_err();
    assert_eq!(
        (e.step.as_str(), e.port, e.reason),
        ("s3", Port::Next, Reason::Cycle)
    );
    f.nodes[2].next = "".into();
    assert_eq!(validate_flow(&f).unwrap_err().reason, Reason::Exit);
    f.nodes[2].next = "s2".into();
    f.nodes[0].fallback = "stop".into();
    assert_eq!(validate_flow(&f).unwrap_err().reason, Reason::Unreachable);
    f.nodes[0].fallback = "s3".into();
    f.params.remove(0);
    let e = validate_flow(&f).unwrap_err();
    assert_eq!((e.step.as_str(), e.reason), ("s2", Reason::Missing));
    let mut f = draft();
    mutate(
        &mut f,
        1,
        json!({"kind":"repeat","job":"inspect","input":"p2","limit":0,"seconds":2,"until":"complete"}),
    );
    assert_eq!(validate_flow(&f).unwrap_err().reason, Reason::Limit);
    mutate(
        &mut f,
        1,
        json!({"kind":"repeat","job":"inspect","input":"p2","limit":10,"seconds":2,"until":"complete"}),
    );
    assert_eq!(validate_flow(&f).unwrap().cost(), 12);
}
#[test]
fn invalid_paths_block_before_effect() {
    let mut f = draft();
    let bindings = BTreeMap::from([("p2".into(), Binding::Files(vec![14, 15]))]);
    let one = compile_flow(&f, &bindings, Limits::default()).unwrap();
    assert_eq!(one.inputs()["p1"], Binding::Month(3));
    let mut run = bindings.clone();
    run.insert("p1".into(), Binding::Month(4));
    let two = compile_flow(&f, &run, Limits::default()).unwrap();
    assert_eq!(two.inputs()["p1"], Binding::Month(4));
    assert_eq!(one.inputs()["p1"], Binding::Month(3));
    for bad in [
        Binding::Text("window".into()),
        Binding::Files(vec![]),
        Binding::Files(vec![2, 2]),
        Binding::Files(vec![0]),
    ] {
        run.insert("p2".into(), bad);
        assert_eq!(
            compile_flow(&f, &run, Limits::default())
                .unwrap_err()
                .reason,
            Reason::Type
        );
    }
    f.params[1].preset = Some("window:8".into());
    assert_eq!(validate_flow(&f).unwrap_err().reason, Reason::Preset);
    f.params[1].preset = None;
    f.nodes[2].fallback = "x".into();
    let e = compile_flow(&f, &bindings, Limits::default()).unwrap_err();
    assert_eq!(
        (e.step.as_str(), e.port, e.reason),
        ("s3", Port::Fallback, Reason::Exit)
    );
    f.nodes[2].fallback = "stop".into();
    mutate(
        &mut f,
        2,
        json!({"kind":"wait","input":"p2","signal":"build","seconds":0}),
    );
    assert_eq!(validate_flow(&f).unwrap_err().reason, Reason::Limit);
    mutate(
        &mut f,
        2,
        json!({"kind":"wait","input":"p2","signal":"build","seconds":30}),
    );
    assert_eq!(validate_flow(&f).unwrap_err().reason, Reason::Type);
    f.params[1].kind = Kind::Window;
    mutate(
        &mut f,
        1,
        json!({"kind":"repeat","job":"scroll","input":"p2","limit":3,"seconds":12,"until":"found"}),
    );
    mutate(&mut f, 2, json!({"kind":"do","job":"search","args":["p2"]}));
    assert_eq!(validate_flow(&f).unwrap_err().reason, Reason::Search);
    f.no_search = false;
    assert!(validate_flow(&f).is_ok());
    let limits = Limits {
        no_search: true,
        ..Default::default()
    };
    assert_eq!(
        compile_flow(&f, &BTreeMap::new(), limits)
            .unwrap_err()
            .reason,
        Reason::Search
    );
}

#[test]
fn versions_are_atomic_and_restoring_never_reissues_capabilities() {
    let db = Db::open_in_memory().unwrap();
    let book = Library::new(&db);
    assert!(book.heads().unwrap().is_empty());
    let old = draft();
    let v1 = book.save(None, &old).unwrap();
    let mut new = old.clone();
    new.params[0].preset = Some("4".into());
    let v2 = book.save(Some(v1), &new).unwrap();
    assert_eq!(v2.revision, 2);
    assert!(matches!(book.save(Some(v1), &old), Err(StoreError::Stale)));
    assert_eq!(book.read(v1).unwrap(), old);
    assert_eq!(book.read(v2).unwrap(), new);
    let v3 = book.restore(v2, v1).unwrap();
    assert_eq!(book.heads().unwrap()[0].version, v3);
    assert_eq!(book.read(v3).unwrap(), old);
    assert_eq!(book.history(v3.id).unwrap().len(), 3);
    let copy = book.save(None, &old).unwrap();
    assert_ne!(copy.id, v3.id);
    assert!(matches!(book.restore(v3, copy), Err(StoreError::Stale)));
    assert!(book.remove(v2).is_err());
    assert!(book.remove(copy).is_ok());
    assert!(book.read(copy).is_err());
    assert_eq!(book.heads().unwrap().len(), 1);
    let next = book.save(None, &new).unwrap();
    assert_ne!(next.id, copy.id);
    for injected in [
        "control", "focus", "windows", "send", "approved", "cloud", "password", "trigger",
    ] {
        let mut json = serde_json::to_value(&new).unwrap();
        json[injected] = json!(true);
        assert!(serde_json::from_value::<FlowV1>(json).is_err());
    }
    assert!(book.remove(v3).is_ok());
    assert!(book.read(v1).is_err());
}
#[test]
fn migration_keeps_arguments_in_the_original_only() {
    use crate::skills::{NewSkill, SkillBook, SkillParam, SkillStep, SkillStore};
    use std::sync::Arc;
    let db = Arc::new(Db::open_in_memory().unwrap());
    let skills = SkillStore::new(db.clone());
    let book = SkillBook::default();
    let available = BTreeSet::from(["list_files".to_owned(), "read_file".to_owned()]);
    let mut skill = NewSkill {
        name: "Проверить отчёт".into(),
        description: "".into(),
        params: vec![SkillParam {
            name: "file".into(),
            about: "".into(),
        }],
        steps: vec![
            SkillStep {
                tool: "list_files".into(),
                args: json!({"dir":"secret/path"}),
            },
            SkillStep {
                tool: "read_file".into(),
                args: json!({"file":"{{file}}"}),
            },
        ],
    };
    let saved = skills.save(skill.clone()).unwrap();
    let item = crate::flow_import::inspect_legacy(&db, &book, &available)
        .unwrap()
        .pop()
        .unwrap();
    let graph = from_outline(&item).unwrap();
    let raw = serde_json::to_string(&graph).unwrap();
    assert!(!raw.contains("secret/path"));
    assert!(validate_flow(&graph).is_ok());
    let steps = checked_legacy_steps(&db, &book, &available, &graph).unwrap();
    assert_eq!(steps, saved.steps);
    let mut changed = graph.clone();
    changed.nodes.swap(0, 1);
    assert!(checked_legacy_steps(&db, &book, &available, &changed).is_err());
    skill.steps[0].args = json!({"dir":"another"});
    skills.save(skill).unwrap();
    assert!(checked_legacy_steps(&db, &book, &available, &graph).is_err());
    assert_eq!(skills.list().unwrap()[0].steps[0].args["dir"], "another");
}

fn full_report() -> FlowV1 {
    let mut f = draft();
    f.params.push(Param {
        id: "p3".into(),
        name: "Папка".into(),
        kind: Kind::Folder,
        preset: None,
    });
    f.nodes[1].next = "s9".into();
    for (id, job, args, next) in [
        ("s9", Job::Save, vec!["p3".into()], "s10"),
        ("s10", Job::Present, vec![], "end"),
    ] {
        f.nodes.push(Node {
            id: id.into(),
            label: String::new(),
            op: Op::Do { job, args },
            next: next.into(),
            fallback: "stop".into(),
        });
    }
    f
}

#[test]
fn monthly_command_binds_only_the_checked_path_and_its_current_revision() {
    let db = Db::open_in_memory().unwrap();
    let lib = Library::new(&db);
    let mut f = full_report();
    f.nodes.reverse();
    let v = lib.save(None, &f).unwrap();
    let r = MonthlyRun::prepare(&lib, v, "2026-04").unwrap();
    assert_eq!(r.path.month, "p1");
    assert_eq!(r.path.ask, "s3");
    assert_eq!(r.path.report, "s2");
    assert_eq!(r.path.save, "s9");
    assert_eq!(r.path.present, "s10");
    assert_eq!(r.period, "2026-04");
    assert_eq!(lib.read(v).unwrap().params[0].preset.as_deref(), Some("3"));
    for bad in [
        "2026-00",
        "2026-20",
        "2026-03/..",
        "2026-3",
        "0000-01",
        "March",
    ] {
        assert!(MonthlyRun::prepare(&lib, v, bad).is_none(), "{bad}");
    }
    assert!(r.current(&lib));
    let later = lib.save(Some(v), &f).unwrap();
    assert!(!r.current(&lib));
    assert!(MonthlyRun::prepare(&lib, v, "2026-03").is_none());
    lib.remove(later).unwrap();
    assert!(MonthlyRun::prepare(&lib, later, "2026-03").is_none());
}

#[test]
fn a_similar_diagram_does_not_grant_a_save_step() {
    assert!(MonthlyPath::recognize(&draft()).is_none());
    let mut f = full_report();
    f.nodes[1].next = "s10".into();
    f.nodes[1].fallback = "s9".into();
    assert!(MonthlyPath::recognize(&f).is_none());
    let mut f = full_report();
    f.nodes[3].fallback = "s10".into();
    assert!(MonthlyPath::recognize(&f).is_none());
    let mut f = full_report();
    f.nodes[2].next = "s9".into();
    assert!(MonthlyPath::recognize(&f).is_none());
    let mut f = full_report();
    f.nodes[4].op = Op::Do {
        job: Job::Send,
        args: vec!["p2".into()],
    };
    assert!(MonthlyPath::recognize(&f).is_none());
}

#[test]
fn monthly_documents_store_roles_and_checks_but_never_a_file_grant() {
    let db = Db::open_in_memory().unwrap();
    let book = Library::new(&db);
    let version = book.save(None, &full_report()).unwrap();
    let encoded: String = db
        .with_conn(|c| {
            c.query_row(
                "SELECT body FROM flow_revisions WHERE family=?1 AND revision=?2",
                rusqlite::params![version.id, version.revision],
                |row| row.get(0),
            )
        })
        .unwrap();
    let mut stored: serde_json::Value = serde_json::from_str(&encoded).unwrap();
    let document = &stored["documents"];
    assert_eq!(
        document["roles"],
        json!(["template", "regions", "destination"])
    );
    assert_eq!(
        document["checks"],
        json!([
            "revisions",
            "period",
            "unique_regions",
            "layout",
            "totals",
            "readback"
        ])
    );
    assert_eq!(document["outputs"], json!(["xlsx", "docx", "pptx", "pdf"]));
    assert_eq!(document["files"], "p2");
    assert_eq!(document["folder"], "p3");
    assert_eq!(document["period"], "p1");
    assert_eq!(
        document["columns"],
        json!({"region":"A4","date":"B4","amount":"C4"})
    );
    for period in ["2026-03", "2026-04"] {
        let run = MonthlyRun::prepare(&book, version, period).unwrap();
        let run = serde_json::to_value(&run).unwrap();
        assert_eq!(run["path"]["documents"], *document);
        assert_eq!(run["version"], serde_json::to_value(version).unwrap());
        assert_eq!(run["period"], period);
    }
    for (key, value) in [
        ("folder", json!("private/old")),
        ("checks", json!([])),
        ("columns", json!({"region":"A4","date":"C4","amount":"B4"})),
        ("grant", json!(17)),
        ("roles", json!(["template", "regions", "template"])),
    ] {
        let mut bad = stored.clone();
        bad["documents"][key] = value;
        assert!(!serde_json::from_value::<FlowV1>(bad).is_ok_and(|v| validate_flow(&v).is_ok()));
    }
    stored.as_object_mut().unwrap().remove("documents");
    let old = serde_json::from_value::<FlowV1>(stored).unwrap();
    assert!(MonthlyPath::recognize(&old).is_some());
    assert_eq!(old, book.read(version).unwrap());
}
