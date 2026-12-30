use super::*;
use mika_core::{
    document_scope::DocumentPick,
    work_order::{Goal, OrderContext, Scope, WorkOrders},
    EventBus,
};
use std::fs;

fn task() -> OrderContext {
    let orders = WorkOrders::new(EventBus::new(16));
    let id = orders.begin(Goal::new("Проверка"), Scope::default());
    OrderContext {
        stamp: orders.stamp(id).unwrap(),
        orders,
    }
}

#[test]
fn two_same_lines_and_duplicate_filenames_require_fresh_proofs() {
    let temp = tempfile::tempdir().unwrap();
    let mut picks = vec![];
    for folder in ["one", "two"] {
        let dir = temp.path().join(folder);
        fs::create_dir(&dir).unwrap();
        let path = dir.join("отчёт.md");
        fs::write(&path, "Текст\n\nсУмма 291\nсумма 291\n").unwrap();
        picks.push(DocumentPick::file(path));
    }
    let ctx = task();
    let scope = DocumentScope::select(ctx.clone(), picks.clone()).unwrap();
    let shelf = Sources::open(scope.clone(), Limits::default()).unwrap();
    let result = shelf.search("Сумма").unwrap();
    assert_eq!(result.items.len(), 4);
    assert!(!result.more);
    assert_eq!(result.items[0].locator, "строка 3");
    assert_eq!(result.items[1].locator, "строка 4");
    assert_eq!(result.items[2].file, 1);
    assert!(!serde_json::to_string(&result).unwrap().contains("291"));
    let key = shelf.key(1, 2).unwrap();
    let quote = shelf.reveal(&key).unwrap();
    assert_eq!(quote.text, "сумма 291");
    assert_eq!(quote.locator, "строка 4");
    let new = Sources::open(
        DocumentScope::select(ctx.clone(), picks).unwrap(),
        Limits::default(),
    )
    .unwrap();
    assert!(matches!(new.reveal(&key), Err(Skip::Revoked)));
    fs::write(
        temp.path().join("two/отчёт.md"),
        "Текст\n\nсУмма 291\nсумма 192\n",
    )
    .unwrap();
    assert!(matches!(shelf.reveal(&key), Err(Skip::Changed)));
    let left = shelf.search("сумма").unwrap();
    assert_eq!(left.items.len(), 2);
    assert_eq!(left.unavailable, vec![(1, Skip::Changed)]);
    scope.revoke();
    assert!(matches!(shelf.search("сумма"), Err(Skip::Revoked)));
}

#[test]
fn search_and_readback_limit_output_and_center_query() {
    let temp = tempfile::tempdir().unwrap();
    let p = temp.path().join("длинный.txt");
    fs::write(
        &p,
        format!("{}цель{}\n", "я".repeat(1100), "ю".repeat(900)).repeat(80),
    )
    .unwrap();
    let scope = DocumentScope::select(task(), vec![DocumentPick::file(p)]).unwrap();
    let shelf = Sources::open(scope, Limits::default()).unwrap();
    let hits = shelf.search("ЦЕЛЬ").unwrap();
    assert!(hits.more);
    let quote = shelf.read(0, 0, "ЦЕЛЬ").unwrap();
    assert!(quote.text.contains("цель"));
    assert!(quote.text.chars().count() <= 600 && quote.before && quote.after);
    assert!(matches!(
        shelf.read(0, 0, "другой запрос"),
        Err(Skip::NoText)
    ));
    assert!(matches!(shelf.read(1, 0, "цель"), Err(Skip::NotSelected)));
}
