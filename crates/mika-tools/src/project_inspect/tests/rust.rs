use super::*;

#[test]
fn the_rust_diagnostic_and_proposed_edit_retain_their_own_rows() {
    let error = Diagnostic {
        code: "RustSyntax".into(),
        line: Some(3),
        column: Some(5),
        message: "expected `;`".into(),
    };
    let source = |path: &str, line: &str| {
        let mut file = Source::test(
            0,
            path,
            &format!("fn calc() {{\n    {line}\n    value\n}}\n"),
        );
        file.meta.format = "rust".into();
        file
    };
    let expected = "let value = 20 * 2";
    let edit = correction(&source("src/lib.rs", expected), &error).unwrap();
    assert_eq!(edit.line, 2);
    assert_eq!(edit.after, "    let value = 20 * 2;");
    for (path, text) in [
        ("build.rs", expected),
        ("tests/library.rs", expected),
        ("src/lib.rs", "let value = call()"),
        ("src/lib.rs", "let value = 1 +"),
        ("src/lib.rs", "let value = 3 // note"),
        ("src/lib.rs", "let value = unsafe { new() }"),
    ] {
        assert!(correction(&source(path, text), &error).is_none());
    }
}

#[tokio::test]
#[ignore = "runs the bounded helper built from the same code as the desktop app"]
async fn rust_syntax_never_builds_the_package_or_resolves_module_paths() {
    use std::io::Write;
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("Нативная часть");
    fs::create_dir_all(root.join("src")).unwrap();
    let sentinel = temp.path().join("unexpected-build");
    let build = format!(
        "fn main() {{ std::fs::write({}, b\"no\").unwrap(); }}",
        serde_json::to_string(&sentinel).unwrap()
    );
    let text="#[path=\"../../outside.rs\"] mod external;\npub fn total(n:u32)->u32 {\n    let value = n * 2\n    value\n}\n";
    fs::write(
        temp.path().join("outside.rs"),
        "this invalid file is out of scope",
    )
    .unwrap();
    fs::write(
        root.join("Cargo.toml"),
        "[package]\nname=\"pricing\"\nversion=\"0.1.0\"\nedition=\"2021\"\nbuild=\"build.rs\"\n",
    )
    .unwrap();
    fs::write(root.join("build.rs"), &build).unwrap();
    fs::write(root.join("src/lib.rs"), text).unwrap();
    fs::write(root.join("src/codegen.rs"), "include!(\"not-built.rs\");\n").unwrap();
    let selected = root.clone();
    let (reviews, orders, jobs) = fixture();
    let view = reviews
        .open(orders, 501, move || Ok(Some((vec![selected], vec![]))))
        .await
        .unwrap()
        .unwrap();
    let profiles = reviews.profiles(501).unwrap();
    let index = profiles
        .iter()
        .position(|p| p.language == Language::Rust)
        .unwrap();
    let file = view
        .files
        .iter()
        .find(|file| file.path == "src/lib.rs")
        .unwrap()
        .id;
    assert!(matches!(
        reviews.plan_checks(501, index),
        Err(Reason::Untrusted)
    ));
    let plan = reviews.plan_inspection(501, index).unwrap();
    assert_eq!(plan.files.len(), 3);
    assert_eq!(plan.command.args, ["--mika-parse-rust"]);
    assert_eq!(plan.tools.len(), 1);
    assert!(jobs.list().is_empty());
    let scan = complete(&reviews, &jobs, 501, &plan, Verdict::Failed).await;
    let diagnostic = &scan.checks[0].issues[0];
    assert_eq!(diagnostic.id, file);
    assert_eq!(diagnostic.error.line, Some(4));
    assert_eq!(diagnostic.proposed.as_ref().unwrap().line, 3);
    let source = reviews
        .inspection_source(501, &plan.ticket, Phase::Before, file)
        .unwrap();
    let repair = reviews.plan_repair(501, &plan.ticket, &[file]).unwrap();
    let repaired = complete(&reviews, &jobs, 501, &repair, Verdict::Verified).await;
    let result = reviews
        .inspection_source(501, &repair.ticket, Phase::Full, file)
        .unwrap();
    assert_eq!(result.text, text.replace("n * 2\n", "n * 2;\n"));
    let owner = format!("// Owner note\n{text}");
    fs::write(root.join("src/lib.rs"), &owner).unwrap();
    let transfer = reviews
        .plan_inspection_transfer(501, &repair.ticket)
        .unwrap();
    assert!(transfer.changes[0].merged);
    let written = complete(&reviews, &jobs, 501, &transfer, Verdict::Verified).await;
    let issue = &written.checks[0].issues[0];
    assert_eq!(issue.error.line, Some(5));
    assert_eq!(issue.proposed.as_ref().unwrap().line, 4);
    assert_eq!(
        fs::read_to_string(root.join("src/lib.rs")).unwrap(),
        owner.replace("n * 2\n", "n * 2;\n")
    );
    reviews.undo_inspection(501, &transfer.ticket).unwrap();
    let restored = reviews.inspection_status(501).unwrap().unwrap();
    assert_eq!(fs::read_to_string(root.join("src/lib.rs")).unwrap(), owner);
    assert_eq!(fs::read_to_string(root.join("build.rs")).unwrap(), build);
    assert!(!sentinel.exists());
    if let Some(path) = std::env::var_os("MIKA_TEST_RUST_INSPECTION") {
        let packet = serde_json::json!({"view":view,"profiles":profiles,"scan":scan,"source":source,"repaired":repaired,"result":result,"written":written,"restored":restored});
        fs::File::options()
            .write(true)
            .create_new(true)
            .open(path)
            .unwrap()
            .write_all(&serde_json::to_vec(&packet).unwrap())
            .unwrap();
    }
    assert!(reviews.close(501).await.unwrap());
}
