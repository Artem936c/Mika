use super::*;
use crate::{
    policy::gate::selected_project,
    work_order::{Goal, OrderContext, Scope, WorkOrders},
    EventBus,
};

fn project() -> (ProjectScope, Document) {
    let orders = WorkOrders::new(EventBus::new(32));
    let id = orders.begin(
        Goal::new("Проверить выбранное в редакторе"),
        Scope::default(),
    );
    let ctx = OrderContext {
        stamp: orders.stamp(id).unwrap(),
        orders,
    };
    let root = std::env::temp_dir().join("example");
    let scope = selected_project(ctx, vec![root.clone()], vec![root.join("private")]).unwrap();
    let document = Document {
        identity: Identity {
            product: Product::VsCode,
            pid: 73,
            window: "window-2".into(),
            path: root.join("src/lib.rs"),
            root,
            solution: None,
            jetbrains: None,
        },
        environment: None,
        pause: None,
        version: 7,
        selection: [3, 8],
        dirty: false,
        trusted: true,
        features: Features {
            reveal: true,
            edit: true,
            ..Default::default()
        },
    };
    (scope, document)
}

fn session(scope: &ProjectScope, doc: &Document) -> IdeSession {
    IdeSession::start(
        scope.clone(),
        &doc.identity.root,
        &doc.identity.path,
        doc.clone(),
    )
    .unwrap()
}

#[test]
fn ide_reply_requires_task_window_and_document_version() {
    let (scope, doc) = project();
    let ctx = session(&scope, &doc);
    let stamp = scope.owner();
    assert!(ctx.permits(stamp, &doc, Operation::Edit));
    for change in [
        |d: &mut Document| d.identity.window = "different window".into(),
        |d: &mut Document| d.identity.pid += 1,
        |d: &mut Document| d.identity.path = d.identity.root.join("other/lib.rs"),
        |d: &mut Document| d.identity.root = d.identity.root.join("child"),
        |d: &mut Document| d.version -= 1,
        |d: &mut Document| d.version += 1,
        |d: &mut Document| d.dirty = true,
        |d: &mut Document| d.trusted = false,
        |d: &mut Document| d.selection = [20, 25],
        |d: &mut Document| d.features.edit = false,
    ] {
        let mut stale = doc.clone();
        change(&mut stale);
        assert!(!ctx.permits(stamp, &stale, Operation::Edit));
    }
    let mut changed = stamp;
    changed.epoch += 1;
    assert!(!ctx.permits(changed, &doc, Operation::Edit));
    changed = stamp;
    changed.task_id.0 += 1;
    assert!(!ctx.permits(changed, &doc, Operation::Edit));

    let mut dirty = doc.clone();
    dirty.dirty = true;
    let readonly = session(&scope, &dirty);
    assert!(readonly.permits(stamp, &dirty, Operation::Inspect));
    assert!(!readonly.permits(stamp, &dirty, Operation::Edit));
    let mut untrusted = doc.clone();
    untrusted.trusted = false;
    assert!(IdeSession::start(
        scope.clone(),
        &doc.identity.root,
        &doc.identity.path,
        untrusted
    )
    .is_none());
    let mut excluded = doc.clone();
    excluded.identity.path = doc.identity.root.join("private/lib.rs");
    assert!(IdeSession::start(
        scope.clone(),
        &doc.identity.root,
        &excluded.identity.path,
        excluded.clone()
    )
    .is_none());
    scope.revoke();
    assert!(!ctx.permits(stamp, &doc, Operation::Inspect));
    assert!(!ctx.permits(stamp, &doc, Operation::Edit));
}

#[test]
fn ide_revision_changes_only_on_fresh_read_or_confirmed_edit() {
    let (scope, doc) = project();
    let mut ctx = session(&scope, &doc);
    let stamp = scope.owner();
    let mut next = doc.clone();
    next.version += 1;
    next.dirty = true;
    assert!(!ctx.accept(stamp, &doc, Operation::Edit));
    assert!(!ctx.accept(stamp, &next, Operation::Reveal));
    assert!(ctx.accept(stamp, &next, Operation::Edit));
    assert!(ctx.document() == &next);
    assert!(!ctx.accept(stamp, &doc, Operation::Refresh));
    next.version += 1;
    assert!(ctx.accept(stamp, &next, Operation::Refresh));
    next.identity.window.push('3');
    assert!(!ctx.accept(stamp, &next, Operation::Refresh));
}

#[test]
fn ide_solution_change_invalidates_debug_target() {
    let (scope, mut doc) = project();
    let root = doc.identity.root.clone();
    doc.identity.product = Product::VisualStudio;
    doc.identity.path = root.join("src/Source.cpp");
    doc.identity.solution = Some(Solution {
        solution: root.join("Demo.sln"),
        project: root.join("src/Demo.vcxproj"),
        configuration: "Debug".into(),
        platform: "x64".into(),
        project_configuration: "Debug".into(),
        project_platform: "x64".into(),
        process: Some(901),
    });
    let mut owner = session(&scope, &doc);
    let stamp = scope.owner();
    assert!(owner.permits(stamp, &doc, Operation::Inspect));
    for change in [
        |solution: &mut Solution| solution.solution.set_file_name("Other.sln"),
        |solution: &mut Solution| solution.project.set_file_name("Second.vcxproj"),
        |solution: &mut Solution| solution.platform = "ARM64".into(),
        |solution: &mut Solution| solution.configuration = "Release".into(),
        |solution: &mut Solution| solution.project_configuration = "Release".into(),
        |solution: &mut Solution| solution.project_platform = "Win32".into(),
        |solution: &mut Solution| solution.process = Some(902),
        |solution: &mut Solution| solution.process = None,
    ] {
        let mut foreign = doc.clone();
        change(foreign.identity.solution.as_mut().unwrap());
        assert!(!owner.permits(stamp, &foreign, Operation::Inspect));
        assert!(!owner.accept(stamp, &foreign, Operation::Refresh));
        assert!(!owner.permits(stamp, &foreign, Operation::Edit));
    }
    let mut outside = doc.clone();
    outside.identity.solution.as_mut().unwrap().project = root.join("private/Other.csproj");
    assert!(IdeSession::start(scope.clone(), &root, &doc.identity.path, outside).is_none());
    let mut omitted = doc.clone();
    omitted.identity.solution = None;
    assert!(IdeSession::start(scope, &root, &doc.identity.path, omitted).is_none());
}

#[test]
fn ide_missing_product_module_does_not_claim_capability() {
    let (scope, mut doc) = project();
    let root = doc.identity.root.clone();
    doc.identity.product = Product::JetBrains;
    doc.identity.jetbrains = Some(JetBrains {
        product: JetProduct::Rustrover,
        build: "243.28141.41".into(),
        module: Some("selected".into()),
        language: Module::Rust,
        configuration: Some(Configuration {
            kind: "Cargo".into(),
            name: "Test".into(),
        }),
    });
    doc.environment = Some(Environment {
        modules: vec![Module::Debugger, Module::Rust],
        symbols: true,
        indexing: false,
    });
    let mut link = session(&scope, &doc);
    let stamp = scope.owner();
    assert!(link.permits(stamp, &doc, Operation::Reveal));
    assert!(doc.can_show_symbols());
    assert!(doc.can_show_pause());
    assert!(!doc.can_show_dialect());

    let mut indexing = doc.clone();
    indexing.environment.as_mut().unwrap().indexing = true;
    assert!(!link.accept(stamp, &indexing, Operation::Refresh));
    indexing.environment.as_mut().unwrap().symbols = false;
    assert!(link.accept(stamp, &indexing, Operation::Refresh));
    assert!(!link.document().can_show_symbols());
    assert!(!link.document().can_show_pause());

    let mut absent = doc.clone();
    absent.environment.as_mut().unwrap().modules.clear();
    assert!(!link.accept(stamp, &absent, Operation::Refresh));
    absent.environment.as_mut().unwrap().symbols = false;
    assert!(link.accept(stamp, &absent, Operation::Refresh));
    assert!(!absent.can_show_symbols() && !absent.can_show_pause());
    for capability in [
        |e: &mut Features| e.debug = true,
        |e: &mut Features| e.tests = true,
    ] {
        let mut invalid = absent.clone();
        capability(&mut invalid.features);
        assert!(!link.accept(stamp, &invalid, Operation::Refresh));
    }

    let mut other = doc.clone();
    other.identity.jetbrains.as_mut().unwrap().module = Some("other".into());
    assert!(!link.accept(stamp, &other, Operation::Refresh));
    other = doc.clone();
    other.identity.jetbrains.as_mut().unwrap().configuration = None;
    assert!(!link.accept(stamp, &other, Operation::Refresh));

    let mut data = doc;
    data.identity.path = root.join("src/check.sql");
    let jb = data.identity.jetbrains.as_mut().unwrap();
    jb.product = JetProduct::Datagrip;
    jb.language = Module::Database;
    assert!(!data.can_show_dialect());
    data.environment.as_mut().unwrap().modules = vec![Module::Database];
    assert!(data.can_show_dialect());
    assert!(!data.can_show_pause());
    assert!(session(&scope, &data).permits(stamp, &data, Operation::Inspect));
}

#[test]
fn ide_pause_is_a_read_only_location_bound_to_one_trusted_code_buffer() {
    let (scope, mut doc) = project();
    doc.pause = Some(Pause {
        id: "bd29b4c2-da71-4554-a778-9d6276967cab".into(),
        line: 3,
    });
    let allowed = |d: &Document| {
        IdeSession::start(scope.clone(), &d.identity.root, &d.identity.path, d.clone()).is_some()
    };
    assert!(!allowed(&doc));
    doc.features.edit = false;
    assert!(allowed(&doc));
    let link = session(&scope, &doc);
    let mut next = doc.clone();
    next.pause.as_mut().unwrap().line = 4;
    assert!(!link.permits(scope.owner(), &next, Operation::Reveal));
    for bad in [
        |d: &mut Document| d.dirty = true,
        |d: &mut Document| d.pause.as_mut().unwrap().id.clear(),
        |d: &mut Document| d.pause.as_mut().unwrap().line = 0,
        |d: &mut Document| d.features.debug = true,
    ] {
        let mut invalid = doc.clone();
        bad(&mut invalid);
        assert!(!allowed(&invalid));
    }
}
