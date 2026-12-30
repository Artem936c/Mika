use super::*;

#[test]
fn a_property_repair_requires_the_compiler_spelling_and_the_exact_identifier() {
    let text = "  return row.amonut;";
    let mut diagnostic = Diagnostic {
        code: "TS2551".into(),
        line: Some(1),
        column: Some(14),
        message: "Property 'amonut' does not exist on type 'Row'. Did you mean 'amount'?".into(),
    };
    let source = |path: &str, text: &str| {
        let mut file = Source::test(4, path, text);
        file.meta.format = "typed".into();
        file
    };
    let allowed = source("src/math.ts", text);
    assert_eq!(
        correction(&allowed, &diagnostic).unwrap().after,
        "  return row.amount;"
    );
    for (file, line) in [
        ("src/math.test.ts", text),
        ("src/math.d.ts", text),
        ("src/math.ts", "  return row.amonut();"),
        ("src/math.ts", "  return row.amonut = 2;"),
        ("src/math.ts", "  return row.unknown;"),
        ("src/math.ts", "  return row.amonut; // x"),
    ] {
        assert!(
            correction(&source(file, line), &diagnostic).is_none(),
            "{file} {line}"
        );
    }
    diagnostic.column = Some(15);
    assert!(correction(&allowed, &diagnostic).is_none());
    diagnostic.column = Some(14);
    diagnostic.code = "TS2339".into();
    assert!(correction(&allowed, &diagnostic).is_none());
    diagnostic.code = "TS2551".into();
    diagnostic.message = diagnostic.message.replace("amount", "constructor");
    assert!(correction(&allowed, &diagnostic).is_none());
}

#[test]
fn a_target_pass_requires_the_full_map_and_the_exact_compiler_version() {
    let file = Source::test(7, "src/checkout.ts", "export const total = 1;\n");
    let sha = digest(b"full map");
    let data = serde_json::json!({
        "version":"old","audit":false,"control":true,
        "files":[{"id":7,"sha256":file.meta.sha256,"ok":true,"error":null}],
        "types":{"compiler":"6.0.3","mapped":3,"map_sha256":sha}
    });
    let read = |value: &serde_json::Value| {
        let out = Transcript {
            pid: Some(45),
            end: End::Exited,
            exit: Some(0),
            tree_empty: true,
            elapsed_ms: 4,
            stdout: value.to_string(),
            stderr: String::new(),
            complete: true,
            redacted: false,
        };
        parse(
            &[&file],
            "old",
            false,
            Some(super::super::types::Receipt {
                compiler: "6.0.3".into(),
                mapped: 3,
                map_sha256: sha.clone(),
            }),
            &out,
        )
    };
    assert!(read(&data).unwrap().is_empty());
    for (key, value) in [
        ("/types", serde_json::Value::Null),
        ("/types/compiler", serde_json::json!("5.8.1")),
        ("/types/map_sha256", serde_json::json!(digest(b"other map"))),
        ("/types/mapped", serde_json::json!(1)),
    ] {
        let mut fake = data.clone();
        *fake.pointer_mut(key).unwrap() = value;
        assert_eq!(read(&fake), Err(Verdict::Incomplete));
    }
}

fn export(name: &str, data: &serde_json::Value) {
    use std::io::Write;
    if let Some(out) = std::env::var_os("MIKA_TEST_TYPESCRIPT") {
        fs::create_dir_all(&out).unwrap();
        fs::File::options()
            .write(true)
            .create_new(true)
            .open(Path::new(&out).join(format!("{name}.json")))
            .unwrap()
            .write_all(&serde_json::to_vec(data).unwrap())
            .unwrap();
    }
}

#[tokio::test]
#[ignore = "uses a separate installed TypeScript SDK on a disposable package"]
async fn typecheck_covers_local_imports_before_the_typo_is_corrected_and_transferred() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("Клиент оплаты");
    fs::create_dir_all(root.join("src")).unwrap();
    let file = root.join("src/checkout.ts");
    let text="import type { Row } from './model';\nexport function total(row: Row) {\n  return row.amonut;\n}\n";
    let entry = "export interface Row { amount: number; currency: string; }\n";
    let checks="import { total } from './checkout';\nconst v: number=total({amount:12,currency:'RUB'});\nthrow new Error('never executed');\n";
    fs::write(&file, text).unwrap();
    fs::write(root.join("src/model.ts"), entry).unwrap();
    fs::write(root.join("src/checkout.test.ts"), checks).unwrap();
    fs::write(
        root.join("src/цена.d.ts"),
        "export type Currency='RUB'|'USD';\n",
    )
    .unwrap();
    fs::write(
        root.join("tsconfig.json"),
        r#"{"extends":"../untrusted","compilerOptions":{"plugins":[{"name":"outside"}]}}"#,
    )
    .unwrap();
    fs::write(
        root.join("package.json"),
        r#"{"name":"checkout","scripts":{"prepare":"never-run"}}"#,
    )
    .unwrap();
    let (reviews, orders, jobs) = fixture();
    let selected = root.clone();
    let view = reviews
        .open(orders, 330, move || Ok(Some((vec![selected], vec![]))))
        .await
        .unwrap()
        .unwrap();
    let profiles = reviews.profiles(330).unwrap();
    let index = profiles
        .iter()
        .position(|p| p.language == Language::Typescript)
        .unwrap();
    let id = view
        .files
        .iter()
        .find(|f| f.path == "src/checkout.ts")
        .unwrap()
        .id;
    let plain = reviews.plan_inspection(330, index).unwrap();
    let plan = reviews.plan_typecheck(330, index).unwrap();
    assert_ne!(plan.version, plain.version);
    assert!(reviews
        .start_inspection(330, &plain.ticket, true, jobs.clone())
        .is_err());
    assert!(jobs.list().is_empty());
    assert_eq!(plan.files.len(), 4);
    let sdk = plan.tools[1]
        .path
        .parent()
        .unwrap()
        .to_string_lossy()
        .to_string();
    assert!(Runtime::type_checker(&profiles[index], &[sdk]).is_none());
    let scan = complete(&reviews, &jobs, 330, &plan, Verdict::Failed).await;
    assert_eq!(scan.checks[0].issues.len(), 1);
    let issue = &scan.checks[0].issues[0];
    assert_eq!(issue.id, id);
    assert_eq!(issue.error.code, "TS2551");
    assert_eq!(issue.error.line, Some(3));
    assert_eq!(
        issue.proposed.as_ref().unwrap().after,
        "  return row.amount;"
    );
    let source = reviews
        .inspection_source(330, &plan.ticket, Phase::Before, id)
        .unwrap();
    let repair = reviews.plan_repair(330, &plan.ticket, &[id]).unwrap();
    let maps = repair.types.as_ref().unwrap();
    assert_ne!(Some(&maps.map_sha256), maps.after_sha256.as_ref());
    let repaired = complete(&reviews, &jobs, 330, &repair, Verdict::Verified).await;
    assert_eq!(repaired.checks[1].files, vec![id]);
    let result = reviews
        .inspection_source(330, &repair.ticket, Phase::Full, id)
        .unwrap();
    assert_eq!(result.text, text.replace("amonut", "amount"));
    assert_eq!(fs::read_to_string(&file).unwrap(), text);
    let owner = format!("// Owner note\n{text}");
    fs::write(&file, &owner).unwrap();
    let transfer = reviews
        .plan_inspection_transfer(330, &repair.ticket)
        .unwrap();
    let revised = transfer.types.as_ref().unwrap();
    assert_ne!(revised.map_sha256, maps.map_sha256);
    assert_ne!(revised.after_sha256, maps.after_sha256);
    let written = complete(&reviews, &jobs, 330, &transfer, Verdict::Verified).await;
    assert!(written.written);
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        owner.replace("amonut", "amount")
    );
    reviews.undo_inspection(330, &transfer.ticket).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), owner);
    assert_eq!(
        fs::read_to_string(root.join("src/model.ts")).unwrap(),
        entry
    );
    assert_eq!(
        fs::read_to_string(root.join("src/checkout.test.ts")).unwrap(),
        checks
    );
    let restored = reviews.inspection_status(330).unwrap().unwrap();
    export(
        "checkout",
        &serde_json::json!({"view":view,"profiles":profiles,"plain":plain,"scan":scan,"source":source,"repaired":repaired,"result":result,"written":written,"restored":restored}),
    );
    assert!(reviews.close(330).await.unwrap());
}

#[tokio::test]
#[ignore = "verifies scope, disabled checks and absent modules in a disposable package"]
async fn typecheck_never_loads_external_modules_declarations_or_suppressed_assertions() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("module");
    fs::create_dir_all(root.join("src")).unwrap();
    fs::write(temp.path().join("outside.ts"), "export const secret=5;").unwrap();
    fs::write(
        temp.path().join("other.d.ts"),
        "declare const secret: number;",
    )
    .unwrap();
    fs::write(root.join("tsconfig.json"), "{}").unwrap();
    for (file, text) in [
        (
            "relative.ts",
            "import { secret } from '../../outside';\nconsole.log(secret);",
        ),
        (
            "external.ts",
            "/// <reference path=\"../../other.d.ts\" />\nexport const x=1;",
        ),
        (
            "unchecked.ts",
            "// @ts-nocheck\nexport const result: string=false;",
        ),
        ("ignored.ts", "// @ts-ignore\nexport const n: string=1;"),
        ("side.ts", "import './not-here';"),
        ("valid.ts", "throw new Error('not run');"),
    ] {
        fs::write(root.join("src").join(file), text).unwrap();
    }
    let (reviews, orders, jobs) = fixture();
    reviews
        .open(orders, 331, move || Ok(Some((vec![root], vec![]))))
        .await
        .unwrap()
        .unwrap();
    let plan = reviews.plan_typecheck(331, 0).unwrap();
    let scan = complete(&reviews, &jobs, 331, &plan, Verdict::Failed).await;
    let errors = &scan.checks[0].issues;
    assert_eq!(errors.len(), 5);
    assert_eq!(
        errors
            .iter()
            .filter(|e| e.error.code == "TS_SUPPRESSED")
            .count(),
        2
    );
    let reported = |path: &str| {
        let file = plan.files.iter().find(|f| f.path == path).unwrap();
        &errors
            .iter()
            .find(|issue| issue.id == file.id)
            .unwrap()
            .error
    };
    assert_eq!(reported("src/relative.ts").code, "TS2307");
    assert!(matches!(
        reported("src/side.ts").code.as_str(),
        "TS2307" | "TS2882"
    ));
    assert!(matches!(
        reported("src/external.ts").code.as_str(),
        "TS6053" | "TS6231"
    ));
    assert!(errors.iter().all(|e| e.proposed.is_none()));
    assert!(reviews.plan_inspection_transfer(331, &plan.ticket).is_err());
    export("boundary", &serde_json::json!(scan));
    assert!(reviews.close(331).await.unwrap());
}

#[tokio::test]
#[ignore = "checks existing local package sources as data without installing dependencies"]
async fn typecheck_real_packages_preserves_each_source_and_repeats_the_same_diagnostics() {
    let frontend = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../frontend");
    let mut reports = vec![];
    for (key, package, min) in [
        (341, "node_modules/@jridgewell/sourcemap-codec", 5),
        (342, "node_modules/@jridgewell/trace-mapping", 9),
        (343, ".", 100),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("Карта файлов");
        let origin = frontend.join(package);
        collect_sources(&origin.join("src"), &root.join("src"), Language::Typescript);
        for name in ["tsconfig.json", "package.json"] {
            let path = origin.join(name);
            if path.is_file() {
                fs::copy(path, root.join(name)).unwrap();
            }
        }
        let (reviews, orders, jobs) = fixture();
        let selected = root.clone();
        reviews
            .open(orders, key, move || Ok(Some((vec![selected], vec![]))))
            .await
            .unwrap()
            .unwrap();
        let profiles = reviews.profiles(key).unwrap();
        let index = profiles
            .iter()
            .position(|p| p.language == Language::Typescript)
            .unwrap();
        let plan = reviews.plan_typecheck(key, index).unwrap();
        assert!(plan.files.len() >= min);
        let started = Instant::now();
        let scan = complete(&reviews, &jobs, key, &plan, Verdict::Failed).await;
        let elapsed = started.elapsed().as_millis() as u64;
        assert_eq!(scan.checks[0].issues, scan.checks[1].issues);
        assert!(scan.checks[0].issues.iter().any(|issue| matches!(
            issue.error.code.as_str(),
            "TS2307" | "TS2591" | "TS2580" | "TS2688"
        )));
        for item in &plan.files {
            assert_eq!(
                digest(&fs::read(root.join(&item.path)).unwrap()),
                item.sha256
            );
        }
        eprintln!(
            "Checked {package}, {} files, {} findings, {elapsed} ms",
            plan.files.len(),
            scan.checks[0].issues.len()
        );
        reports.push(serde_json::json!({"report":scan,"elapsed_ms":elapsed,"package":package}));
        assert!(reviews.close(key).await.unwrap());
    }
    export("packages", &serde_json::Value::Array(reports));
}
