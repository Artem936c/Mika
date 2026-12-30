use super::*;
use std::fs;

fn probe(folder: &Path, max: Duration, stop: impl Fn() -> bool) -> Transcript {
    let exe = std::env::current_exe().unwrap();
    let args = [
        "--exact".to_owned(),
        "project_process::tests::worker".to_owned(),
        "--nocapture".to_owned(),
    ];
    launch(&exe, &args, folder, &[], max, stop)
}

#[test]
fn worker() {
    // Only called by probe, in an owned temporary directory.
    if !std::env::args().any(|s| s == "--exact") {
        return;
    }
    let Ok(mode) = fs::read_to_string("test-mode") else {
        return;
    };
    assert!(std::env::var_os("CARGO_HOME")
        .is_some_and(|p| Path::new(&p).starts_with(std::env::current_dir().unwrap())));
    for key in [
        "PATH_HINT",
        "MIKA_DEV_DATA_DIR",
        "CARGO_TARGET_DIR",
        "GITHUB_TOKEN",
        "RUSTUP_HOME",
        "SSH_AUTH_SOCK",
        "NODE_OPTIONS",
        "PYTHONPATH",
        "API_KEY",
    ] {
        assert!(std::env::var_os(key).is_none(), "{key}");
    }
    if mode == "flood" {
        println!("{}", "x".repeat(2 * PIPE_LIMIT));
        eprintln!("failure after long output");
    } else if mode == "secret" {
        println!("api_key=REDACT_THIS_123456789");
    } else if mode == "spawn" {
        fs::write("test-mode", "count").unwrap();
        let mut grandchild = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "project_process::tests::worker", "--nocapture"])
            .spawn()
            .unwrap();
        grandchild.wait().unwrap();
    } else if mode == "count" {
        for i in 1..=400 {
            fs::write("tick", i.to_string()).unwrap();
            std::thread::sleep(Duration::from_millis(15));
        }
    } else if mode == "sleep" {
        std::thread::sleep(Duration::from_secs(4));
    }
}

#[test]
fn project_stop_confirms_descendants_and_keeps_foreign_shell() {
    use mika_core::{
        policy::gate::selected_project,
        work_order::{Goal, OrderContext, Scope, WorkOrders},
        EventBus,
    };
    let stopped = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let orders = WorkOrders::new(EventBus::new(32));
    let id = orders.begin(Goal::new("Local project"), Scope::default());
    let ctx = OrderContext {
        stamp: orders.stamp(id).unwrap(),
        orders: orders.clone(),
    };
    let grant = selected_project(ctx, vec![stopped.path().to_path_buf()], vec![]).unwrap();
    fs::write(stopped.path().join("test-mode"), "spawn").unwrap();
    fs::write(other.path().join("test-mode"), "count").unwrap();
    let other_stop = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|threads| {
        let foreign = threads.spawn(|| {
            probe(other.path(), Duration::from_secs(8), || {
                other_stop.load(std::sync::atomic::Ordering::SeqCst)
            })
        });
        let counter = stopped.path().join("tick");
        let foreign_counter = other.path().join("tick");
        let result = probe(stopped.path(), Duration::from_secs(4), || {
            if grant.active() && counter.is_file() && foreign_counter.is_file() {
                assert_eq!(orders.stop_control(), 1);
            }
            !grant.active()
        });
        assert_eq!(result.end, End::Cancelled, "{result:?}");
        assert!(result.tree_empty);
        let before = fs::read(&counter).unwrap();
        let before_other = fs::read(&foreign_counter).unwrap();
        std::thread::sleep(Duration::from_millis(180));
        assert_eq!(before, fs::read(&counter).unwrap());
        assert_ne!(before_other, fs::read(&foreign_counter).unwrap());
        other_stop.store(true, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(foreign.join().unwrap().end, End::Cancelled);
    });
}

#[test]
fn project_process_bounds_output_time_and_creation_failure() {
    let temp = tempfile::tempdir().unwrap();
    let p = temp.path();
    let timeout = Duration::from_secs(4);
    fs::write(p.join("test-mode"), "sleep").unwrap();
    let never = probe(p, timeout, || true);
    assert_eq!(never.end, End::Cancelled);
    assert!(never.pid.is_none());
    let attempts = std::cell::Cell::new(0);
    let during_setup = probe(p, timeout, || {
        attempts.set(attempts.get() + 1);
        attempts.get() > 1
    });
    assert!(during_setup.pid.is_none());
    assert_eq!(during_setup.end, End::Cancelled);
    let launched = probe(p, Duration::from_millis(125), || false);
    assert_eq!(launched.end, End::Timeout);
    assert!(launched.tree_empty);
    fs::write(p.join("test-mode"), "flood").unwrap();
    let flood = probe(p, timeout, || false);
    assert!(!flood.complete && flood.tree_empty, "{:?}", flood.end);
    assert!(flood.stdout.len() <= PIPE_LIMIT);
    assert!(flood.stderr.contains("failure after long output"));
    fs::write(p.join("test-mode"), "secret").unwrap();
    let secret = probe(p, timeout, || false);
    assert!(!secret.stdout.contains("REDACT_THIS"));
    assert!(secret.redacted);
    let missing = launch(&p.join("not-installed"), &[], p, &[], timeout, || false);
    assert_eq!(missing.end, End::SpawnFailed);
    assert_eq!(missing.pid, None);
    assert!(!missing.complete);
}

#[test]
fn go_telemetry_is_off_before_the_first_version_probe() {
    let tmp = tempfile::tempdir().unwrap();
    let mut command = Command::new(format!("go{}", std::env::consts::EXE_SUFFIX));
    private_env(&mut command, tmp.path(), &[]).unwrap();
    let mode = tmp.path().join(".mika-home/go/telemetry/mode");
    assert_eq!(fs::read_to_string(&mode).as_deref().ok(), Some("off\n"));
    assert!(!mode.with_file_name("upload").exists());
    fs::write(&mode, "local\n").unwrap();
    assert!(private_env(&mut command, tmp.path(), &[]).is_err());
    assert_eq!(fs::read_to_string(mode).unwrap(), "local\n");
}

#[cfg(windows)]
#[test]
fn msvc_discovery_is_limited_to_rust_build_tools() {
    for (tool, needs_catalogue) in [
        ("cargo.exe", true),
        (r"C:\Tools\RUSTC.EXE", true),
        ("notrustc.exe", false),
        ("node.exe", false),
    ] {
        let mut cmd = Command::new(tool);
        cmd.env_clear();
        windows::rust_build_environment(&mut cmd).unwrap();
        let vars: Vec<_> = cmd.get_envs().collect();
        assert_eq!(vars.len(), usize::from(needs_catalogue));
        if needs_catalogue {
            assert!(vars[0].0.eq_ignore_ascii_case("ProgramData"));
            assert!(Path::new(vars[0].1.unwrap()).is_dir());
        }
    }
}

#[test]
fn debug_registers_only_a_new_owned_process_before_inspection() {
    use std::cell::Cell;

    let exe = std::env::current_exe().unwrap();
    let args = [
        "--exact".to_owned(),
        "project_process::tests::worker".to_owned(),
        "--nocapture".to_owned(),
    ];
    for limit in [0, 1, 2, 3, usize::MAX] {
        let root = tempfile::tempdir().unwrap();
        let registered = Cell::new(None);
        let calls = Cell::new(0);
        let transcript = launch_tracked(
            &exe,
            &args,
            root.path(),
            &[],
            Duration::from_secs(5),
            || {
                calls.set(calls.get() + 1);
                calls.get() > limit
            },
            |pid| {
                assert_ne!(pid, std::process::id());
                assert!(registered.replace(Some(pid)).is_none());
            },
        );
        if limit < 3 {
            assert!(registered.get().is_none());
        } else {
            assert!(registered.get().is_some());
            assert_eq!(registered.get(), transcript.pid);
        }
        assert!(transcript.tree_empty);
        if limit == usize::MAX {
            assert_eq!(transcript.exit, Some(0));
            assert_eq!(transcript.end, End::Exited);
        } else {
            assert_eq!(transcript.end, End::Cancelled);
        }
    }
}
