use super::*;
use mika_core::{
    demo::{typed_step, Action, Role, Target},
    flow::{FlowV1, Library},
    work_order::{VisualOrder, WorkOrders},
    EventBus,
};
use std::fs;
fn start() -> (VisualOrder, OrderContext) {
    let orders = WorkOrders::new(EventBus::new(10));
    let task = orders.queue_local().visual("Copy once", true).unwrap();
    let owner = task.current().unwrap();
    (task, owner)
}
fn save_as(db: &Db) -> Version {
    let step = typed_step(1, Role::Button, Action::Press, Target::SaveCopy).unwrap();
    let flow:FlowV1=serde_json::from_value(serde_json::json!({
        "v":1,"name":"Make copy","phrase":"","no_search":true,"first":"s1",
        "params":[{"id":"p1","name":"One","kind":"window","preset":null}],
        "nodes":[{"id":"s1","label":"","op":{"kind":"element","step":step,"window":"p1","value":null},"next":"end","fallback":"stop"}]
    })).unwrap();
    Library::new(db).save(None, &flow).unwrap()
}
fn inspect(db: &Db, o: &OrderContext, v: Version, path: &Path) -> Result<Review, Error> {
    review(
        db,
        o,
        v,
        "s1",
        path.join("source.txt"),
        path.join("out/result.txt"),
        Mode::Create,
    )
}
fn ready(r: Review) -> Box<CopyPlan> {
    let Review::Ready(p) = r else {
        panic!("expected a review")
    };
    p
}
fn files(dir: &Path) -> usize {
    fs::read_dir(dir.join("out")).unwrap().count()
}
fn setup() -> (tempfile::TempDir, Db, Version) {
    let tmp = tempfile::tempdir().unwrap();
    let db = Db::open(&tmp.path().join("checks.db")).unwrap();
    let version = save_as(&db);
    fs::create_dir(tmp.path().join("out")).unwrap();
    (tmp, db, version)
}
#[test]
fn repair_one_step_creates_one_output() {
    let (tmp, db, v) = setup();
    let path = tmp.path();
    let (_task, o) = start();
    assert!(inspect(&db, &o, v, path).is_err());
    assert_eq!(files(path), 0);
    fs::write(path.join("source.txt"), b"March 297400").unwrap();
    let p = ready(inspect(&db, &o, v, path).unwrap());
    let info = p.summary();
    let payload = serde_json::to_string(&info).unwrap();
    assert!(
        !payload.contains("checks.db")
            && !payload.contains("297400")
            && !payload.contains(&*path.to_string_lossy())
    );
    assert_eq!(files(path), 0);
    let result = p.publish(&db, || true).unwrap();
    assert!(!result.reused);
    assert_eq!(result.attempt, info.attempt);
    let Review::Verified(prior) = inspect(&db, &o, v, path).unwrap() else {
        panic!()
    };
    assert_eq!(prior.attempt, result.attempt);
    assert!(prior.reused);
    assert_eq!(files(path), 1);
    assert_eq!(
        fs::read(path.join("out/result.txt")).unwrap(),
        b"March 297400"
    );
    assert_eq!(fs::read(path.join("source.txt")).unwrap(), b"March 297400");
}
#[test]
fn copy_finished_by_owner_during_review_is_reused_without_overwrite() {
    let (tmp, db, v) = setup();
    let path = tmp.path();
    let (_task, o) = start();
    fs::write(path.join("source.txt"), b"first").unwrap();
    let p = ready(inspect(&db, &o, v, path).unwrap());
    fs::write(path.join("out/result.txt"), b"first").unwrap();
    let proof = p.publish(&db, || true).unwrap();
    assert!(proof.reused);
    assert_eq!(files(path), 1);
    fs::write(path.join("out/result.txt"), b"other").unwrap();
    assert!(matches!(inspect(&db, &o, v, path), Err(Error::Different)));
    assert_eq!(fs::read(path.join("out/result.txt")).unwrap(), b"other");
}
#[test]
fn changed_parent_replacement_and_revocation_never_write_to_new_objects() {
    for case in 0..5 {
        let (tmp, db, v) = setup();
        let path = tmp.path();
        let (_task, o) = start();
        fs::write(path.join("source.txt"), b"first").unwrap();
        let p = ready(inspect(&db, &o, v, path).unwrap());
        match case {
            0 => {
                fs::rename(path.join("out"), path.join("old")).unwrap();
                fs::create_dir(path.join("out")).unwrap();
            }
            1 => {
                fs::rename(path.join("source.txt"), path.join("old")).unwrap();
                fs::write(path.join("source.txt"), b"first").unwrap();
            }
            2 => {
                fs::write(path.join("source.txt"), b"other").unwrap();
            }
            3 => {
                o.orders.stop_control();
            }
            _ => {}
        }
        assert!(p.publish(&db, || case != 4).is_err());
        assert_eq!(files(path), 0)
    }
}
#[test]
fn proof_can_never_create_a_missing_file_or_accept_a_link_or_mismatched_type() {
    let (tmp, db, v) = setup();
    let path = tmp.path();
    let (_task, o) = start();
    let src = path.join("source.txt");
    let dest = path.join("out/result.txt");
    fs::write(&src, b"March").unwrap();
    assert!(review(&db, &o, v, "s1", src.clone(), dest.clone(), Mode::Verify).is_err());
    assert!(review(&db, &o, v, "s1", src.clone(), src.clone(), Mode::Create).is_err());
    for to in [
        "result.exe",
        "result.docx",
        "..",
        "result.txt:ads",
        "NUL.txt",
    ] {
        assert!(review(
            &db,
            &o,
            v,
            "s1",
            src.clone(),
            path.join("out").join(to),
            Mode::Create
        )
        .is_err());
    }
    assert_eq!(files(path), 0);
    fs::hard_link(&src, &dest).unwrap();
    assert!(review(&db, &o, v, "s1", src, dest, Mode::Verify).is_err());
}
#[test]
fn real_process_exit_after_begin_never_creates_a_second_file() {
    const CHILD: &str = "MIKA_REPLAY_COPY_EXIT_FIXTURE";
    const NAME: &str =
        "replay::copy::tests::real_process_exit_after_begin_never_creates_a_second_file";
    if let Ok(stage) = std::env::var(CHILD) {
        let path = std::env::current_dir().unwrap();
        assert!(path
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("mika-copy-check-"));
        assert_eq!(
            fs::read(path.join("source.txt")).unwrap(),
            b"test-only-copy"
        );
        let db = Db::open(&path.join("checks.db")).unwrap();
        let v = Library::new(&db).heads().unwrap()[0].version;
        let (_task, o) = start();
        let plan = ready(inspect(&db, &o, v, &path).unwrap());
        if stage == "0" {
            std::process::exit(82)
        }
        let _ = plan.publish_at(
            &db,
            || true,
            |at| {
                if at.to_string() == stage {
                    std::process::exit(82)
                }
            },
        );
        panic!("exit point not reached")
    }
    for stage in 0..3 {
        let tmp = tempfile::Builder::new()
            .prefix("mika-copy-check-")
            .tempdir()
            .unwrap();
        let path = tmp.path();
        fs::write(path.join("source.txt"), b"test-only-copy").unwrap();
        fs::create_dir(path.join("out")).unwrap();
        let db = Db::open(&path.join("checks.db")).unwrap();
        let v = save_as(&db);
        drop(db);
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .current_dir(path)
            .args(["--exact", NAME])
            .env(CHILD, stage.to_string())
            .output()
            .unwrap();
        assert_eq!(
            child.status.code(),
            Some(82),
            "{}",
            String::from_utf8_lossy(&child.stderr)
        );
        let db = Db::open(&path.join("checks.db")).unwrap();
        let (_task, o) = start();
        let result = inspect(&db, &o, v, path);
        match stage {
            0 => {
                let p = ready(result.unwrap());
                assert_eq!(p.summary().attempt, 1);
                assert_eq!(files(path), 0);
                p.publish(&db, || true).unwrap();
            }
            1 => {
                assert!(matches!(result, Err(Error::Uncertain)));
                assert_eq!(files(path), 0);
                continue;
            }
            _ => assert!(matches!(result,Ok(Review::Verified(summary)) if summary.attempt==1)),
        }
        assert_eq!(files(path), 1);
        assert_eq!(
            fs::read(path.join("out/result.txt")).unwrap(),
            b"test-only-copy"
        );
    }
}

#[test]
fn new_object_between_begin_and_install_is_never_overwritten() {
    for identical in [false, true] {
        let (tmp, db, v) = setup();
        let root = tmp.path();
        let (_task, o) = start();
        fs::write(root.join("source.txt"), b"original").unwrap();
        let to = root.join("out/result.txt");
        let plan = ready(inspect(&db, &o, v, root).unwrap());
        let attempt = plan.summary().attempt;
        let other = if identical { "original" } else { "human edits" };
        let result = plan.publish_at(
            &db,
            || true,
            |at| {
                assert_eq!(at, 1);
                fs::write(&to, other).unwrap()
            },
        );
        assert!(matches!(result, Err(Error::Uncertain)));
        assert_eq!(fs::read_to_string(&to).unwrap(), other);
        assert_eq!(files(root), 1);
        let next = inspect(&db, &o, v, root);
        if identical {
            assert!(
                matches!(next,Ok(Review::Verified(info)) if info.reused && info.attempt==attempt)
            )
        } else {
            assert!(matches!(next, Err(Error::Different)));
        }
    }
}
