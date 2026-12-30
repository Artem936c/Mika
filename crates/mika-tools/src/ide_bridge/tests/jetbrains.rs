use super::*;

#[tokio::test]
async fn ide_product_metadata_cannot_bypass_module_or_index_guards() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("source.rs");
    let original = "fn held() {}\n";
    fs::write(&path, original).unwrap();
    let (_owner, reviews) = open(root.path()).await;
    let target = reviews.ide_target(45, 0).unwrap();
    let document: Document = serde_json::from_value(json!({
        "identity": {"product":"jetbrains","pid":22,"window":"test","root":root.path(),"path":path,
            "jetbrains": {"product":"rustrover", "build":"243.28141.41","module":"sample",
                "configuration":{"name":"demo","kind":"Cargo"},"language":"rust"}
        },
        "environment": {"indexing":false,"symbols":true,"modules":["rust","debugger"]},
        "version":5,"dirty":false,"trusted":true,"selection":[3,7],"features":{"reveal":true}
    }))
    .unwrap();
    let read = |doc: Document, options: Value| {
        let mut data = json!({"task":"45.8","text":original});
        data.as_object_mut()
            .unwrap()
            .extend(options.as_object().unwrap().clone());
        Observed::read(&target, doc, serde_json::from_value(data).unwrap())
    };
    let metadata = json!({
        "symbols":[{"line":1,"name":"held"}], "paused_line":1,
        "configurations":[{"kind":"Cargo","name":"demo"}]
    });
    let accepted = read(document.clone(), metadata.clone()).unwrap();
    assert_eq!(accepted.view.symbols[0].name, "held");
    assert_eq!(accepted.view.paused_line, Some(1));
    assert_eq!(accepted.view.configurations[0].kind, "Cargo");
    assert!(read(document.clone(), json!({"dialect":"SQL"})).is_err());
    assert!(read(document.clone(), json!({"paused_line":82})).is_err());
    let mut indexing = document.clone();
    indexing.environment.as_mut().unwrap().indexing = true;
    indexing.environment.as_mut().unwrap().symbols = false;
    assert!(read(indexing, metadata.clone()).is_err());
    let mut missing = document.clone();
    missing.environment.as_mut().unwrap().modules.clear();
    missing.environment.as_mut().unwrap().symbols = false;
    assert!(read(missing, metadata.clone()).is_err());
    let mut dirty = document;
    dirty.dirty = true;
    assert!(read(dirty, metadata).is_err());
    reviews.shutdown().await.unwrap();
}

#[tokio::test]
#[ignore = "requires Java 21 and the built Kotlin adapter tests"]
async fn ide_bridge_jetbrains_contract() {
    let cp = std::env::var_os("MIKA_TEST_JETBRAINS_CP").expect("test JAR, Kotlin stdlib and Gson");
    let mut host = tokio::process::Command::new("java");
    host.args(["-Xmx128m", "-cp"])
        .arg(cp)
        .arg("mika.editor.BridgeTestKt");
    paired_editor_contract(host).await;
}
