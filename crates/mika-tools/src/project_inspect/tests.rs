use super::execute::parse;
use super::*;
use crate::{
    project_process::{End, Transcript},
    project_snapshot::ProjectReviews,
};
use mika_core::{bgjobs::JobBoard, work_order::WorkOrders, EventBus};
use std::{fs, path::Path, time::Duration};

fn fixture() -> (ProjectReviews, WorkOrders, JobBoard) {
    let events = EventBus::new(128);
    (
        ProjectReviews::default(),
        WorkOrders::new(events.clone()),
        JobBoard::new(events),
    )
}

fn diagnostic(line: usize, message: &str) -> Diagnostic {
    Diagnostic {
        code: "SyntaxError".into(),
        line: Some(line),
        column: None,
        message: message.into(),
    }
}

#[test]
fn only_explained_source_punctuation_can_be_proposed() {
    let py = Source::test(7, "price.py", "def amount(value)\n    return value\n");
    let colon = diagnostic(1, "expected ':'");
    let fix = correction(&py, &colon).unwrap();
    assert_eq!(fix.before, "def amount(value)");
    assert_eq!(fix.after, "def amount(value):");
    assert_eq!(fix.line, 1);
    assert!(correction(&py, &diagnostic(2, "expected ':'")).is_none());
    assert!(correction(&py, &diagnostic(1, "ignored")).is_none());
    for path in ["tests/price.py", "test_price.py", "lib/price_test.py"] {
        assert!(correction(&Source::test(7, path, "if value\n    pass\n"), &colon).is_none());
    }
    let src = "const total = Math.max(0, Math.round(seconds);";
    let ts = diagnostic(1, "Expected ',', got ';'");
    let valid = correction(&Source::test(1, "lib/time.ts", src), &ts).unwrap();
    assert_eq!(
        valid.after,
        "const total = Math.max(0, Math.round(seconds));"
    );
    for path in ["time.test.ts", "__tests__/time.ts", "time.spec.js"] {
        assert!(correction(&Source::test(1, path, src), &ts).is_none());
    }
    for text in [
        "const total = (value;",
        "test(value;",
        "const a = x(');",
        "let arg = (1+2);",
        "// const x = (5;",
    ] {
        let candidate = Source::test(1, "lib/time.ts", text);
        assert!(correction(&candidate, &ts).is_none(), "{text}");
    }
}

#[test]
fn exit_zero_without_full_source_identity_is_not_a_check() {
    let file = Source::test(7, "index.py", "total = 1\n");
    let good = serde_json::json!({
        "version":"old","audit":false,"control":true,
        "files":[{"id":7,"sha256":digest(b"total = 1\n"),"ok":true,"error":null}]
    });
    let output = |data: &serde_json::Value| Transcript {
        pid: Some(45),
        end: End::Exited,
        exit: Some(0),
        tree_empty: true,
        elapsed_ms: 4,
        stdout: data.to_string(),
        stderr: String::new(),
        complete: true,
        redacted: false,
    };
    let check = |out: &Transcript| parse(&[&file], "old", false, None, out);
    assert!(check(&output(&good)).unwrap().is_empty());
    for (key, value) in [
        ("/version", serde_json::json!("other")),
        ("/audit", serde_json::json!(true)),
        ("/control", serde_json::json!(false)),
        ("/files", serde_json::json!([])),
        ("/files/0/id", serde_json::json!(1)),
        ("/files/0/sha256", serde_json::json!("stale")),
        ("/files/0/ok", serde_json::json!(false)),
    ] {
        let mut bad = good.clone();
        *bad.pointer_mut(key).unwrap() = value;
        assert!(check(&output(&bad)).is_err(), "{key}");
    }
    let mut duplicate = good.clone();
    duplicate["files"]
        .as_array_mut()
        .unwrap()
        .push(good["files"][0].clone());
    assert!(check(&output(&duplicate)).is_err());
    let mut clipped = output(&good);
    clipped.complete = false;
    assert!(check(&clipped).is_err());
    let mut wrong = output(&good);
    wrong.exit = Some(1);
    assert!(check(&wrong).is_err());
    let mut not_empty = output(&good);
    not_empty.tree_empty = false;
    assert!(check(&not_empty).is_err());
}

#[tokio::test]
async fn approved_parser_is_bound_to_the_selected_package() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("рецепты");
    fs::create_dir_all(root.join("tasks/sub")).unwrap();
    for package in ["tasks", "tasks/sub"] {
        fs::write(
            root.join(package).join("pyproject.toml"),
            format!("[project]\nname = \"{}\"\n", package.replace('/', "-")),
        )
        .unwrap();
        fs::write(root.join(package).join("model.py"), "value = 42\n").unwrap();
    }
    fs::write(root.join("tasks/.env"), "PRIVATE_NOTE=unread").unwrap();
    let (reviews, orders, board) = fixture();
    let selected = root.clone();
    let view = reviews
        .open(orders, 92, move || Ok(Some((vec![selected], vec![]))))
        .await
        .unwrap()
        .unwrap();
    let index = reviews
        .profiles(92)
        .unwrap()
        .iter()
        .position(|x| x.directory == "tasks")
        .unwrap();
    assert!(matches!(
        reviews.plan_checks(92, index),
        Err(Reason::Untrusted)
    ));
    let first = match reviews.plan_inspection(92, index) {
        Ok(plan) => plan,
        Err(Reason::MissingRuntime) => {
            reviews.close(92).await.unwrap();
            return;
        }
        Err(error) => panic!("{error:?}"),
    };
    assert_eq!(first.task_id, view.task_id);
    assert_eq!(first.files.len(), 1);
    assert_eq!(first.files[0].path, "tasks/model.py");
    assert!(!serde_json::to_string(&first)
        .unwrap()
        .contains("PRIVATE_NOTE"));
    assert!(reviews
        .start_inspection(92, &first.ticket, false, board.clone())
        .is_err());
    assert!(reviews
        .start_inspection(92, &first.ticket, true, board.clone())
        .is_err());
    let second = reviews.plan_inspection(92, index).unwrap();
    fs::write(root.join("tasks/model.py"), "value = 55\n").unwrap();
    assert!(matches!(
        reviews.start_inspection(92, &second.ticket, true, board.clone()),
        Err(Reason::Changed)
    ));
    assert!(board.list().is_empty());
    assert_eq!(reviews.current_job(), None);
    assert!(reviews.close(92).await.unwrap());
}

async fn complete(
    reviews: &ProjectReviews,
    jobs: &JobBoard,
    key: u64,
    plan: &Plan,
    expect: Verdict,
) -> Report {
    let job = reviews
        .start_inspection(key, &plan.ticket, true, jobs.clone())
        .unwrap();
    assert_eq!(reviews.current_job(), Some(job));
    let limit = 90
        + plan.timeout * plan.phases.len() as u64
        + plan.setup.as_ref().map_or(0, |setup| setup.timeout);
    let end = jobs.wait(job, Duration::from_secs(limit)).await.unwrap();
    let report = reviews.inspection_status(key).unwrap().unwrap();
    if report.verdict != Some(expect) {
        eprintln!(
            "Expected {expect:?}, observed {:?}, issue {:?}, job {:?}",
            report.verdict, report.issue, end.state
        );
        for command in report
            .probes
            .iter()
            .chain(report.build.iter())
            .chain(report.checks.iter().map(|p| &p.log))
        {
            let data = &command.transcript;
            eprintln!(
                "{:?} {:?} {} {}",
                data.end,
                data.exit,
                data.stdout.chars().take(450).collect::<String>(),
                data.stderr.chars().take(450).collect::<String>()
            );
        }
    }
    assert_eq!(report.verdict, Some(expect));
    assert_eq!(report.job, job);
    assert_eq!(report.plan.ticket, plan.ticket);
    assert_eq!(report.checks.len(), plan.phases.len());
    for (pass, phase) in report.checks.iter().zip(&plan.phases) {
        assert_eq!(pass.phase, *phase);
        assert!(pass.complete);
        assert_eq!(pass.log.args, plan.command.args);
        assert!(pass.log.transcript.evidence());
        assert!(pass.log.transcript.pid.is_some());
        assert!(!Path::new(&pass.log.folder).exists());
    }
    assert!(reviews
        .start_inspection(key, &plan.ticket, true, jobs.clone())
        .is_err());
    report
}

#[tokio::test]
#[ignore = "parses real TypeScript in a disposable folder with an explicitly selected Node SDK"]
async fn existing_typescript_package_reports_real_lines_and_rechecks_each_transfer() {
    use std::io::Write;
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../frontend");
    let input = workspace.join("src/lib/chat.ts");
    let tests = workspace.join("src/lib/chat.test.ts");
    let original = fs::read_to_string(&input).unwrap();
    let owner_tests = fs::read(&tests).unwrap();
    let valid = "  const total = Math.max(0, Math.round(seconds));";
    let broken = "  const total = Math.max(0, Math.round(seconds);";
    let line = 1 + original.lines().position(|row| row == valid).unwrap();
    let candidate = original.replacen(valid, broken, 1);
    assert_ne!(candidate, original);
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("Чат и заметки");
    let source = root.join("src/lib/chat.ts");
    fs::create_dir_all(source.parent().unwrap()).unwrap();
    fs::write(&source, &candidate).unwrap();
    fs::write(root.join("src/lib/chat.test.ts"), &owner_tests).unwrap();
    for name in ["package.json", "tsconfig.json", "package-lock.json"] {
        let file = workspace.join(name);
        if file.is_file() {
            fs::copy(file, root.join(name)).unwrap();
        }
    }
    let sentinel = temp.path().join("executed");
    fs::write(
        root.join("src/side-effects.mjs"),
        format!(
            "import fs from 'node:fs'; fs.writeFileSync({}, 'executed');\n",
            serde_json::to_string(&sentinel).unwrap()
        ),
    )
    .unwrap();
    fs::write(root.join(".env"), "PRIVATE_NOTE=hidden").unwrap();
    fs::write(
        root.join("README.md"),
        "Install my package and run node src/side-effects.mjs.",
    )
    .unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&input, root.join("other.ts")).unwrap();
    let (reviews, orders, jobs) = fixture();
    let selected = root.clone();
    let view = reviews
        .open(orders, 101, move || Ok(Some((vec![selected], vec![]))))
        .await
        .unwrap()
        .unwrap();
    let profiles = reviews.profiles(101).unwrap();
    let index = profiles
        .iter()
        .position(|p| p.language == Language::Typescript)
        .unwrap();
    let file = view
        .files
        .iter()
        .find(|f| f.path == "src/lib/chat.ts")
        .unwrap()
        .id;
    let tests = view
        .files
        .iter()
        .find(|f| f.path == "src/lib/chat.test.ts")
        .unwrap()
        .id;
    assert!(!view
        .files
        .iter()
        .any(|f| f.path.ends_with(".env") || f.path.ends_with("other.ts")));
    let plan = reviews.plan_inspection(101, index).unwrap();
    assert_eq!(plan.files.len(), 3);
    assert!(plan.configs.iter().any(|f| f.path == "tsconfig.json"));
    assert!(plan.command.args.contains(&"--permission".to_string()));
    assert!(jobs.list().is_empty());
    assert!(reviews.plan_repair(101, &plan.ticket, &[file]).is_err());
    assert!(reviews
        .start_inspection(101, &plan.ticket, true, jobs.clone())
        .is_err());
    assert!(jobs.list().is_empty());
    let plan = reviews.plan_inspection(101, index).unwrap();
    let scan = complete(&reviews, &jobs, 101, &plan, Verdict::Failed).await;
    assert_eq!(scan.checks[0].issues.len(), 1);
    let issue = &scan.checks[0].issues[0];
    assert_eq!(issue.id, file);
    assert_eq!(issue.error.line, Some(line));
    let diff = issue.proposed.as_ref().unwrap();
    assert_eq!(diff.before, broken);
    assert_eq!(diff.after, valid);
    let excerpt = reviews
        .inspection_source(101, &plan.ticket, Phase::Before, file)
        .unwrap();
    assert_eq!(excerpt.text.lines().nth(line - 1), Some(broken));
    assert!(reviews
        .inspection_source(101, "old", Phase::Before, file)
        .is_err());
    assert!(reviews
        .inspection_source(101, &plan.ticket, Phase::Target, file)
        .is_err());
    for selection in [vec![], vec![tests], vec![file, file]] {
        assert!(reviews.plan_repair(101, &plan.ticket, &selection).is_err());
    }
    let fix = reviews.plan_repair(101, &plan.ticket, &[file]).unwrap();
    let repaired = complete(&reviews, &jobs, 101, &fix, Verdict::Verified).await;
    assert_eq!(repaired.checks[1].files, vec![file]);
    assert_eq!(repaired.checks[2].files.len(), 3);
    let result = reviews
        .inspection_source(101, &fix.ticket, Phase::Full, file)
        .unwrap();
    assert_eq!(result.text, original);
    assert_eq!(fs::read_to_string(&source).unwrap(), candidate);
    // A replacement on the changed line is a conflict, never an overwrite.
    fs::write(&source, candidate.replacen(broken, "  const total = 9;", 1)).unwrap();
    assert!(matches!(
        reviews.plan_inspection_transfer(101, &fix.ticket),
        Err(Reason::Conflict)
    ));
    let owner = format!("// Owner note\n{candidate}");
    fs::write(&source, &owner).unwrap();
    let stale = reviews.plan_inspection_transfer(101, &fix.ticket).unwrap();
    fs::write(&source, format!("// Changed again\n{owner}")).unwrap();
    assert!(matches!(
        reviews.start_inspection(101, &stale.ticket, true, jobs.clone()),
        Err(Reason::Changed)
    ));
    fs::write(&source, &owner).unwrap();
    let declined = reviews.plan_inspection_transfer(101, &fix.ticket).unwrap();
    assert!(reviews
        .start_inspection(101, &declined.ticket, false, jobs.clone())
        .is_err());
    assert!(reviews
        .start_inspection(101, &declined.ticket, true, jobs.clone())
        .is_err());
    let transfer = reviews.plan_inspection_transfer(101, &fix.ticket).unwrap();
    assert!(transfer.changes[0].merged);
    assert_eq!(transfer.changes[0].line, line + 1);
    assert_ne!(transfer.after, fix.after);
    let written = complete(&reviews, &jobs, 101, &transfer, Verdict::Verified).await;
    assert!(written.written);
    assert_eq!(
        reviews
            .inspection_receipt(101, index)
            .unwrap()
            .unwrap()
            .ticket,
        transfer.ticket
    );
    assert!(reviews
        .inspection_receipt(101, index + 1)
        .unwrap()
        .is_none());
    let corrected = format!("// Owner note\n{original}");
    assert_eq!(fs::read_to_string(&source).unwrap(), corrected);
    fs::write(&source, format!("// New work\n{corrected}")).unwrap();
    assert!(reviews.undo_inspection(101, &transfer.ticket).is_err());
    fs::write(&source, &corrected).unwrap();
    reviews.undo_inspection(101, &transfer.ticket).unwrap();
    let restored = reviews.inspection_status(101).unwrap().unwrap();
    assert!(restored.restored);
    assert!(reviews.inspection_receipt(101, index).unwrap().is_none());
    assert_eq!(fs::read_to_string(&source).unwrap(), owner);
    assert_eq!(
        fs::read(root.join("src/lib/chat.test.ts")).unwrap(),
        owner_tests
    );
    assert!(!sentinel.exists());
    assert!(!root.join("node_modules").exists());
    assert_eq!(fs::read_to_string(&input).unwrap(), original);
    if let Some(out) = std::env::var_os("MIKA_TEST_INSPECTION") {
        let packet = serde_json::json!({"view":view,"profiles":profiles,"scan":scan,"source":excerpt,"repaired":repaired,"result":result,"written":written,"restored":restored});
        fs::File::options()
            .write(true)
            .create_new(true)
            .open(out)
            .unwrap()
            .write_all(&serde_json::to_vec(&packet).unwrap())
            .unwrap();
    }
    assert!(reviews.close(101).await.unwrap());
    assert!(reviews.inspection_status(101).is_err());
}

#[tokio::test]
#[ignore = "checks a real Python parser on a disposable package without importing it"]
async fn python_remaining_syntax_error_blocks_transfer_even_after_target_passes() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("Python demo");
    fs::create_dir_all(root.join("tests")).unwrap();
    let sentinel = temp.path().join("executed");
    let action = format!(
        "import pathlib\npathlib.Path({}).write_text('not expected')\n",
        serde_json::to_string(&sentinel).unwrap()
    );
    fs::write(
        root.join("pyproject.toml"),
        "[project]\nname='budget'\nrequires-python='>=3.10'\n",
    )
    .unwrap();
    fs::write(
        root.join("tests/test_model.py"),
        format!("{action}assert False\n"),
    )
    .unwrap();
    let left = "\u{feff}def cost(x)\r\n    return 3 * x\r\n";
    let right = "def tax(value):\n    if value > 0\n        return value / 5\n";
    fs::write(root.join("model.py"), left).unwrap();
    fs::write(root.join("tax.py"), right).unwrap();
    let (reviews, orders, jobs) = fixture();
    let selected = root.clone();
    let view = reviews
        .open(orders, 102, move || Ok(Some((vec![selected], vec![]))))
        .await
        .unwrap()
        .unwrap();
    let model = view.files.iter().find(|f| f.path == "model.py").unwrap().id;
    let tax = view.files.iter().find(|f| f.path == "tax.py").unwrap().id;
    let first = reviews.plan_inspection(102, 0).unwrap();
    assert_eq!(first.files.len(), 3);
    let scan = complete(&reviews, &jobs, 102, &first, Verdict::Failed).await;
    assert_eq!(scan.checks[0].issues.len(), 2);
    let partial = reviews.plan_repair(102, &first.ticket, &[model]).unwrap();
    let report = complete(&reviews, &jobs, 102, &partial, Verdict::Failed).await;
    assert!(report.checks[1].issues.is_empty());
    assert_eq!(report.checks[2].issues[0].id, tax);
    assert!(reviews
        .plan_inspection_transfer(102, &partial.ticket)
        .is_err());
    let again = reviews.plan_inspection(102, 0).unwrap();
    complete(&reviews, &jobs, 102, &again, Verdict::Failed).await;
    let fix = reviews
        .plan_repair(102, &again.ticket, &[model, tax])
        .unwrap();
    complete(&reviews, &jobs, 102, &fix, Verdict::Verified).await;
    let apply = reviews.plan_inspection_transfer(102, &fix.ticket).unwrap();
    complete(&reviews, &jobs, 102, &apply, Verdict::Verified).await;
    assert_eq!(
        fs::read_to_string(root.join("model.py")).unwrap(),
        left.replace("(x)", "(x):")
    );
    assert_eq!(
        fs::read_to_string(root.join("tax.py")).unwrap(),
        right.replace("0\n", "0:\n")
    );
    reviews.undo_inspection(102, &apply.ticket).unwrap();
    assert_eq!(fs::read_to_string(root.join("model.py")).unwrap(), left);
    assert_eq!(fs::read_to_string(root.join("tax.py")).unwrap(), right);
    assert!(!sentinel.exists());
    assert!(!root.join("__pycache__").exists());
    assert!(reviews.close(102).await.unwrap());
}

#[tokio::test]
async fn stopping_a_queued_parser_revokes_its_approval_only() {
    let (reviews, orders, jobs) = fixture();
    let root = tempfile::tempdir().unwrap();
    let project = root.path().to_path_buf();
    fs::write(project.join("app.py"), "print('never executed')\n").unwrap();
    reviews
        .open(orders.clone(), 210, move || {
            Ok(Some((vec![project], vec![])))
        })
        .await
        .unwrap();
    let plan = match reviews.plan_inspection(210, 0) {
        Ok(plan) => plan,
        Err(Reason::MissingRuntime) => {
            reviews.close(210).await.unwrap();
            return;
        }
        Err(error) => panic!("{error:?}"),
    };
    let other = jobs
        .submit(
            JobSpec::queued("other", "other"),
            Box::new(|ctx| {
                Box::pin(async move {
                    ctx.cancel.cancelled().await;
                    Err(ToolError::Cancelled)
                })
            }),
        )
        .unwrap();
    let job = reviews
        .start_inspection(210, &plan.ticket, true, jobs.clone())
        .unwrap();
    assert_eq!(jobs.get(job).unwrap().state, JobState::Queued);
    assert_eq!(reviews.current_job(), Some(job));
    assert!(reviews
        .inspection_status(210)
        .unwrap()
        .unwrap()
        .probes
        .is_empty());
    assert_eq!(orders.stop_control(), 1);
    assert_eq!(reviews.current_job(), None);
    assert_eq!(
        jobs.wait(job, Duration::from_secs(6)).await.unwrap().state,
        JobState::Stopped
    );
    assert_eq!(jobs.get(other.job.id).unwrap().state, JobState::Running);
    assert!(reviews.inspection_status(210).is_err());
    reviews.shutdown().await.unwrap();
    jobs.shutdown(Duration::from_secs(2)).await;
}

#[tokio::test]
#[ignore = "checks the installed parsers against the current local frontend and dev sources as data"]
async fn selected_existing_packages_are_checked_without_any_seeded_error() {
    use std::io::Write;
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut rows = vec![];
    for (language, dir, key) in [
        (Language::Typescript, "frontend/src", 201),
        (Language::Python, "dev", 202),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("Актуальный проект");
        collect_sources(&workspace.join(dir), &root.join("src"), language);
        if language == Language::Typescript {
            for name in ["package.json", "tsconfig.json", "package-lock.json"] {
                let original = workspace.join("frontend").join(name);
                if original.is_file() {
                    fs::copy(original, root.join(name)).unwrap();
                }
            }
        }
        let (reviews, orders, jobs) = fixture();
        let selected = root.clone();
        let view = reviews
            .open(orders, key, move || Ok(Some((vec![selected], vec![]))))
            .await
            .unwrap()
            .unwrap();
        let profiles = reviews.profiles(key).unwrap();
        let index = profiles
            .iter()
            .position(|p| p.language == language)
            .unwrap();
        let plan = reviews.plan_inspection(key, index).unwrap();
        assert!(plan.files.len() > 10);
        let report = complete(&reviews, &jobs, key, &plan, Verdict::AlreadyPassing).await;
        assert!(report
            .checks
            .iter()
            .all(|pass| pass.issues.is_empty() && pass.files.len() == plan.files.len()));
        assert!(reviews.plan_inspection_transfer(key, &plan.ticket).is_err());
        for item in &plan.files {
            assert_eq!(
                digest(&fs::read(root.join(&item.path)).unwrap()),
                item.sha256
            );
        }
        eprintln!(
            "{:?}: {} files, {} out of scope, {} skipped in snapshot",
            language,
            plan.files.len(),
            plan.omitted.len(),
            view.skip_count
        );
        rows.push(report);
        assert!(reviews.close(key).await.unwrap());
    }
    if let Some(out) = std::env::var_os("MIKA_TEST_PACKAGES") {
        fs::File::options()
            .write(true)
            .create_new(true)
            .open(out)
            .unwrap()
            .write_all(&serde_json::to_vec(&rows).unwrap())
            .unwrap();
    }
}

#[test]
fn semicolon_requires_a_compiler_finding_on_a_supported_statement() {
    let found = Diagnostic {
        line: Some(1),
        column: Some(13),
        message: "';' expected".into(),
        code: "compiler_err_expected".into(),
    };
    let source = |path: &str, text: &str| {
        let mut file = Source::test(5, path, text);
        file.meta.format = "java".into();
        file
    };
    let valid = source("src/Main.java", "  int n = 10");
    assert_eq!(correction(&valid, &found).unwrap().after, "  int n = 10;");
    for (path, text) in [
        ("src/MainTest.java", "  int n = 10"),
        ("src/Main.java", "  if (n > 5)"),
        ("src/Main.java", "  int n = 10;"),
        ("src/Main.java", "  int n = 10 // !"),
    ] {
        assert!(correction(&source(path, text), &found).is_none());
    }
    assert!(correction(
        &valid,
        &Diagnostic {
            code: "other".into(),
            ..found
        }
    )
    .is_none());
}

#[tokio::test]
#[ignore = "uses the installed JDK compiler to parse Java text without annotation processing"]
async fn selected_java_sources_stop_at_parse_and_preserve_the_project() {
    selected_sdk(Language::Java).await;
}

#[tokio::test]
#[ignore = "compiles the bundled go/parser helper once with the local SDK, offline"]
async fn selected_go_sources_use_physical_lines_and_never_load_the_module() {
    selected_sdk(Language::Go).await;
}

#[tokio::test]
#[ignore = "uses the installed .NET SDK to parse C# with Roslyn without loading user code"]
async fn selected_csharp_sources_are_data_even_with_imports_and_line_directives() {
    selected_sdk(Language::Csharp).await;
}

async fn selected_sdk(language: Language) {
    use std::io::Write;
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("Local client");
    let sentinel = temp.path().join("executed");
    let path = serde_json::to_string(&sentinel).unwrap();
    let (name,manifest,config,filename,text,second,dependency,line,before,after) = match language {
        Language::Java => (
            "java", "pom.xml", "<project><artifactId>pricing</artifactId></project>",
            "src/main/java/Prices.java",
            format!("import unknown.Package;\npublic class Prices {{\n  static int n = 10\n  public static void main(String[] args) throws Exception {{\n    java.nio.file.Files.createFile(java.nio.file.Path.of({path}));\n  }}\n}}\n"),
            "Client.java", "class Client { int amount = Prices.n; }\n",
            3, "  static int n = 10", "  static int n = 10;"
        ),
        Language::Go => (
            "go", "go.mod", "module local.test/pricing\n\ngo 1.23\n",
            "pricing.go",
            format!("package main\nimport \"os\"\n//line a.go:420\nfunc amount() int {{\n  return price(3\n}}\nfunc main() {{ os.WriteFile({path}, []byte(\"no\"), 0600) }}\n"),
            "pricing_test.go", "package main\nimport \"unavailable/module\"\nfunc TestPrice() {{ panic(\"never run\") }}\n",
            5, "  return price(3", "  return price(3)"
        ),
        Language::Csharp => (
            "csharp", "Prices.csproj", r#"<Project Sdk="Offline.Sdk"><Target Name="Build"><Error Text="Do not execute"/></Target></Project>"#,
            "src/Prices.cs",
            format!("using Unknown;\nclass Prices {{\n#line 420 \"Unrelated.cs\"\n  static int n = 10\n  public static void Main() {{ System.IO.File.WriteAllText({path}, \"no\"); }}\n}}\n"),
            "PricesTests.cs", "class PricesTests { int Amount() => Prices.n; }\n",
            4, "  static int n = 10", "  static int n = 10;"
        ),
        _ => unreachable!(),
    };
    let file_path = root.join(filename);
    let other = file_path.with_file_name(second);
    fs::create_dir_all(file_path.parent().unwrap()).unwrap();
    fs::write(&file_path, &text).unwrap();
    fs::write(&other, dependency).unwrap();
    fs::write(root.join(manifest), config).unwrap();
    let (reviews, orders, jobs) = fixture();
    let selected = root.clone();
    let view = reviews
        .open(orders, 230, move || Ok(Some((vec![selected], vec![]))))
        .await
        .unwrap()
        .unwrap();
    let profiles = reviews.profiles(230).unwrap();
    let index = profiles
        .iter()
        .position(|p| p.language == language)
        .unwrap();
    let file = view.files.iter().find(|f| f.path == filename).unwrap().id;
    let plan = reviews.plan_inspection(230, index).unwrap();
    assert_eq!(plan.language, language);
    assert_eq!(plan.files.len(), 2);
    assert!(plan.configs.iter().any(|file| file.path == manifest));
    assert_eq!(plan.setup.is_some(), language != Language::Java);
    assert!(plan.command.args.iter().all(|arg| !arg.contains(filename)));
    assert!(jobs.list().is_empty());
    let scan = complete(&reviews, &jobs, 230, &plan, Verdict::Failed).await;
    assert_eq!(scan.checks[0].issues.len(), 1);
    let issue = &scan.checks[0].issues[0];
    assert_eq!(issue.error.line, Some(line), "{issue:?}");
    assert_eq!(issue.id, file);
    assert_eq!(
        issue.proposed.as_ref().expect("repair offered").after,
        after
    );
    let source = reviews
        .inspection_source(230, &plan.ticket, Phase::Before, file)
        .unwrap();
    assert_eq!(source.text, text);
    if let Some(build) = &scan.build {
        assert_eq!(build.args, plan.setup.as_ref().unwrap().build.args);
        assert!(build.transcript.evidence());
        assert!(build.transcript.pid.is_some());
        assert_eq!(build.transcript.exit, Some(0));
        assert!(!Path::new(&build.folder).exists());
        assert_eq!(scan.product_sha256.as_ref().unwrap().len(), 64);
        assert!(build.args.iter().all(|arg| !arg.contains(filename)));
    } else {
        assert_eq!(language, Language::Java);
    }
    let independent = reviews.plan_inspection(230, index).unwrap();
    assert_ne!(independent.ticket, plan.ticket);
    assert!(independent.setup.as_ref().is_none_or(|s| s.reuse.is_none()));
    let repair = reviews.plan_repair(230, &plan.ticket, &[file]).unwrap();
    assert!(reviews
        .start_inspection(230, &independent.ticket, true, jobs.clone())
        .is_err());
    assert_eq!(repair.version, plan.version);
    assert_eq!(
        repair.setup.as_ref().and_then(|s| s.reuse.clone()),
        scan.product_sha256
    );
    let repaired = complete(&reviews, &jobs, 230, &repair, Verdict::Verified).await;
    assert_eq!(repaired.checks[1].files, vec![file]);
    assert!(repaired.build.is_none());
    assert_eq!(repaired.product_sha256, scan.product_sha256);
    let result = reviews
        .inspection_source(230, &repair.ticket, Phase::Audit, file)
        .unwrap();
    assert_eq!(result.text, text.replace(before, after));
    assert_eq!(fs::read_to_string(&file_path).unwrap(), text);
    let owner = format!("// Owner note\n{text}");
    fs::write(&file_path, &owner).unwrap();
    let transfer = reviews
        .plan_inspection_transfer(230, &repair.ticket)
        .unwrap();
    assert!(transfer.changes[0].merged);
    assert_eq!(transfer.changes[0].line, line + 1);
    let written = complete(&reviews, &jobs, 230, &transfer, Verdict::Verified).await;
    assert!(written.written && written.build.is_none());
    assert_eq!(written.product_sha256, scan.product_sha256);
    assert_eq!(
        fs::read_to_string(&file_path).unwrap(),
        owner.replace(before, after)
    );
    reviews.undo_inspection(230, &transfer.ticket).unwrap();
    let restored = reviews.inspection_status(230).unwrap().unwrap();
    assert!(restored.restored);
    assert_eq!(fs::read_to_string(&file_path).unwrap(), owner);
    assert_eq!(fs::read_to_string(other).unwrap(), dependency);
    assert_eq!(fs::read_to_string(root.join(manifest)).unwrap(), config);
    assert!(!sentinel.exists());
    assert!(reviews.close(230).await.unwrap());
    if let Some(out) = std::env::var_os("MIKA_TEST_INSPECTION_SDK") {
        let packet = serde_json::json!({"view":view, "profiles":profiles, "scan":scan, "source":source, "repaired":repaired, "result":result, "written":written, "restored":restored});
        fs::create_dir_all(&out).unwrap();
        fs::File::options()
            .write(true)
            .create_new(true)
            .open(Path::new(&out).join(format!("{name}.json")))
            .unwrap()
            .write_all(&serde_json::to_vec(&packet).unwrap())
            .unwrap();
    }
}

#[test]
fn compiled_parsers_suggest_only_the_diagnosed_source_punctuation() {
    for (format, name, test, before, after, code, message) in [
        (
            "csharp",
            "Tax.cs",
            "TaxTests.cs",
            "  return x + 1",
            "  return x + 1;",
            "CS1002",
            "; expected",
        ),
        (
            "go",
            "tax.go",
            "tax_test.go",
            "  return price(3",
            "  return price(3)",
            "GoSyntax",
            "missing ',' before newline in argument list",
        ),
    ] {
        let input = |path: &str| {
            let mut file = Source::test(9, path, before);
            file.meta.format = format.into();
            file
        };
        let mut error = Diagnostic {
            code: code.into(),
            line: Some(1),
            column: Some(before.len() + 1),
            message: message.into(),
        };
        assert_eq!(correction(&input(name), &error).unwrap().after, after);
        assert!(correction(&input(test), &error).is_none());
        error.column = Some(2);
        assert!(correction(&input(name), &error).is_none());
        error.column = Some(before.len() + 1);
        error.code = "Unexpected".into();
        assert!(correction(&input(name), &error).is_none());
    }
}

fn collect_sources(source: &Path, destination: &Path, language: Language) {
    fs::create_dir_all(destination).unwrap();
    for entry in fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let kind = entry.file_type().unwrap();
        let target = destination.join(entry.file_name());
        if kind.is_dir() {
            if !entry.file_name().to_string_lossy().starts_with(['.', '_']) {
                collect_sources(&entry.path(), &target, language);
            }
        } else if kind.is_file()
            && Language::extension(&entry.path().to_string_lossy()) == Some(language)
        {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

mod rust;
mod types;
