use super::*;
fn dispatch(ctx: &Ctx, grant: LocalRequest, origin: Origin, choices: Vec<Rule>) {
    if !grant.is_current() || !allowed(ctx) {
        return;
    }
    if let Some(app) = ctx.app.get() {
        let id = ctx.starts.manual.store(grant, origin, choices);
        if origin == Origin::Shortcut {
            crate::window::summon(app)
        }
        let _ = app.emit_to(
            "island",
            crate::tray::UI_CHANNEL,
            serde_json::json!({"action":"flow_route","token":id}),
        );
    }
}
pub fn prompt(ctx: &Ctx, text: &str, origin: Origin) -> bool {
    let (name, wake) = {
        let cfg = ctx.config.lock();
        (
            cfg.assistant.name.clone(),
            cfg.assistant.wake_phrase.clone(),
        )
    };
    let grant = ctx.session.orders.queue_local();
    match Book::new(&ctx.db).words(origin, text, &[&name, &wake]) {
        Ok(None) => false,
        Ok(Some(choices)) => {
            dispatch(ctx, grant, origin, choices);
            true
        }
        // Even a failed local lookup cannot send a command to the model.
        Err(_) => {
            dispatch(ctx, grant, origin, vec![]);
            true
        }
    }
}
pub fn shortcut(ctx: &Ctx, id: u64) {
    let grant = ctx.session.orders.queue_local();
    if let Ok(rule) = Book::new(&ctx.db).manual(id, Origin::Shortcut) {
        dispatch(ctx, grant, Origin::Shortcut, vec![rule]);
    }
}
