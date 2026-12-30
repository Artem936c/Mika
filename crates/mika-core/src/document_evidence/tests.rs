use super::*;
use crate::{
    document_scope::DocumentPick,
    work_order::{Goal, OrderContext, Scope, WorkOrders},
    EventBus,
};

fn selection() -> (OrderContext, DocumentScope, PathBuf, PathBuf) {
    let orders = WorkOrders::new(EventBus::new(8));
    let id = orders.begin(Goal::new("Сравнить"), Scope::default());
    let task = OrderContext {
        stamp: orders.stamp(id).unwrap(),
        orders,
    };
    let a = std::env::temp_dir().join("A").join("Выручка.xlsx");
    let b = std::env::temp_dir().join("B").join("Выручка.xlsx");
    let scope = DocumentScope::select(
        task.clone(),
        vec![DocumentPick::file(a.clone()), DocumentPick::file(b.clone())],
    )
    .unwrap();
    (task, scope, a, b)
}

#[test]
fn source_anchor_belongs_to_version_and_task() {
    let (task, scope, a, b) = selection();
    let make = |file: &Path, piece, location: &str| {
        Anchor::new(&scope, file, &"a".repeat(64), piece, location).unwrap()
    };
    let cell = make(&a, 1, "Данные!C4");
    assert_ne!(cell, make(&b, 1, "Данные!C4"));
    assert_ne!(cell, make(&a, 3, "Данные!C4"));
    let page = make(&a, 2, "стр. 1");
    assert_eq!(
        locate_evidence(&scope, &page, &a, &"a".repeat(64)),
        Ok((2, "стр. 1"))
    );
    assert_eq!(
        locate_evidence(&scope, &page, &a, &"b".repeat(64)),
        Err(Conflict::Changed)
    );
    assert_eq!(
        locate_evidence(&scope, &page, &b, &"a".repeat(64)),
        Err(Conflict::Different)
    );
    let second = DocumentScope::select(task.clone(), scope.picks().to_vec()).unwrap();
    assert_eq!(
        locate_evidence(&second, &cell, &a, &"a".repeat(64)),
        Err(Conflict::Expired)
    );
    assert!(matches!(
        Finding::derive(
            &scope,
            "RUB",
            "2026-03",
            "SUM",
            vec![cell.clone(), cell.clone()]
        ),
        Err(Conflict::Different)
    ));
    let result = Finding::derive(
        &scope,
        "RUB",
        "2026-03",
        "SUM",
        vec![cell.clone(), make(&b, 1, "Данные!C4")],
    )
    .unwrap();
    assert_eq!(result.sources().len(), 2);
    assert!(Finding::derive(&second, "RUB", "2026-03", "SUM", result.sources().to_vec()).is_err());
    task.orders
        .finish(task.stamp, crate::work_order::Outcome::Stopped);
    assert_eq!(
        locate_evidence(&scope, &cell, &a, &"a".repeat(64)),
        Err(Conflict::Expired)
    );
    assert!(!format!("{cell:?}").contains("Выручка"));
}

#[test]
fn crop_maps_back_to_the_original_page_or_monitor() {
    let rect = Crop {
        pixels: [1200, 800],
        original: [-1920, 130, -1320, 530],
    };
    assert_eq!(
        rect.locate([3, 20, 1099, 800]),
        Some([-1919, 140, -1370, 530])
    );
    assert_eq!(rect.locate([3, 20, 1201, 800]), None);
    assert_eq!(rect.locate([3, 20, 3, 800]), None);
    assert_eq!(
        Crop {
            pixels: [0, 10],
            ..rect
        }
        .locate([0, 0, 7, 4]),
        None
    );
    assert_eq!(
        Crop {
            pixels: [100, 100],
            original: [i32::MIN, 0, i32::MAX, 10]
        }
        .locate([0, 0, 100, 100]),
        Some([i32::MIN, 0, i32::MAX, 10])
    );
}
