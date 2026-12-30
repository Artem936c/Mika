//! Numbered panels can be scrolled without focus. Only an explicitly
//! selected grid cell or point can use the physical wheel, and only when
//! no background movement was attempted.
use super::*;
use mika_core::target_grid::scroll::{verify_change, Change};
use std::time::Duration;

fn uncertain() -> ToolError {
    failed(msg(
        "Не удалось подтвердить прокрутку нужной области. Проверь окно. Повторять движение не буду.",
        "I couldn't verify which area scrolled. Check the window. I won't repeat the movement.",
    ))
}

fn contains(outer: Area, inside: Area) -> bool {
    inside.valid()
        && outer.contains((inside.x, inside.y))
        && outer.contains((inside.x + inside.w - 1, inside.y + inside.h - 1))
}

impl TargetGridTool {
    pub(super) async fn visible_regions(
        &self,
        id: u64,
        g: &Guide,
        bounds: Area,
        cancel: &CancellationToken,
    ) -> Result<Vec<RegionInfo>, ToolError> {
        if cancel.is_cancelled() {
            return Err(ToolError::Cancelled);
        }
        let ui = self.0.ui.clone();
        let mut regions = tokio::task::spawn_blocking(captured(move || ui.scroll_regions(id)))
            .await
            .map_err(|_| stale())?
            .map_err(failed)?;
        if cancel.is_cancelled() || !unchanged(&*self.0.windows, g) || regions.len() > 99 {
            return Err(stale());
        }
        regions.sort_unstable_by_key(|r| (r.area.y, r.area.x));
        for (i, r) in regions.iter().enumerate() {
            let a = r.area;
            if !contains(g.frame.display.bounds, a)
                || !contains(bounds, a)
                || r.key.is_empty()
                || a.w < (64. * g.frame.display.scale).ceil() as i32
                || a.h < (48. * g.frame.display.scale).ceil() as i32
                || !self.0.windows.owns_point(id, a.center().0, a.center().1)
                || regions[..i]
                    .iter()
                    .any(|prev| prev.key == r.key || overlap(rect(prev.area), rect(a)) > 0)
            {
                return Err(failed(msg(
                    "Не могу однозначно разделить области. Открой выбранный список целиком.",
                    "I can't separate these areas reliably. Make the selected list fully visible.",
                )));
            }
        }
        Ok(regions)
    }

    pub(super) async fn scroll_once(
        &self,
        ctx: &OrderContext,
        req: &Request,
        gesture: Gesture,
        cancel: &CancellationToken,
    ) -> Result<ToolOutput, ToolError> {
        let g = self.frame(ctx, req)?;
        let s = self.selected(ctx, req)?;
        let id = s.window.id;
        let p = s.point;
        let step = Step::prepare(&self.0, id)?;
        step.method(false)?;
        let bounds = g
            .layout
            .iter()
            .find(|(key, _)| key.handle == id)
            .ok_or_else(stale)?
            .1;
        let book = &ctx.orders.targets;
        // A displayed target is never usable twice, even after a change
        // during permission review, a refusal to focus or a slow provider.
        if cancel.is_cancelled() || !book.dismiss(req.revision) {
            return Err(ToolError::Cancelled);
        }
        let ready = || {
            if cancel.is_cancelled()
                || !unchanged(&*self.0.windows, &g)
                || !self.0.windows.owns_point(id, p.0, p.1)
            {
                return Err(stale());
            }
            step.verify()
        };
        ready()?;
        let before = self.visible_regions(id, &g, bounds, cancel).await?;
        ready()?;
        let chosen = match gesture.to {
            Destination::Region(number) => {
                if before != g.regions || number == 0 {
                    return Err(stale());
                }
                Some(before.get(usize::from(number - 1)).ok_or_else(stale)?)
            }
            Destination::Here | Destination::Cell(_) => before.iter().find(|r| r.area.contains(p)),
        };
        if let Some(region) = chosen {
            if !region.can_move(gesture.lines) {
                return Err(failed(msg(
                    "Список уже у края. Прокрутку не выполняла.",
                    "The list is already at the edge. No movement was made.",
                )));
            }
            let target = region.clone();
            let ui = self.0.ui.clone();
            let stop = cancel.clone();
            tokio::task::spawn_blocking(captured(move || {
                if stop.is_cancelled() {
                    return Err(ToolError::Cancelled);
                }
                ui.move_region(id, target, gesture.lines)
                    .map_err(|_| uncertain())
            }))
            .await
            .map_err(|_| uncertain())??;
            // Only observations are retried. The action itself cannot recur.
            for ms in [0, 80, 180, 280] {
                if ms > 0 {
                    tokio::select! {
                        _=cancel.cancelled()=>return Err(ToolError::Cancelled),
                        _=tokio::time::sleep(Duration::from_millis(ms))=>{}
                    }
                }
                ready().map_err(|_| uncertain())?;
                let after = self
                    .visible_regions(id, &g, bounds, cancel)
                    .await
                    .map_err(|_| uncertain())?;
                ready().map_err(|_| uncertain())?;
                match verify_change(&before, &after, region, gesture) {
                    Change::Moved => {
                        return Ok(ToolOutput::new(msg(
                            "Проверила прокрутку выбранной области. Мышь свободна.",
                            "The selected area scrolled as requested. Your mouse is free.",
                        ))
                        .with_data(json!({"scroll":"verified"})))
                    }
                    Change::Waiting => {}
                    Change::Unexpected => break,
                }
            }
            return Err(uncertain());
        }
        let _lease=step.foreground(msg(
            "В этой точке нет фоновой прокрутки. Понадобятся мышь и активное окно.",
            "Background scrolling isn't available at this point. I'll need the mouse and focus.",
        )).await?;
        ready()?;
        if self.visible_regions(id, &g, bounds, cancel).await? != before {
            return Err(stale());
        }
        ready()?;
        step.pointer(
            crate::pointer::Hit::new(p, None),
            crate::pointer::Motion::Wheel(i32::from(gesture.lines)),
            None,
            cancel,
        )
        .await?;
        Ok(ToolOutput::new(msg(
            "Передала движение колеса в выбранную точку. Программа не показывает положение прокрутки, проверь результат.",
            "I sent wheel input at the selected point. This app doesn't report the scroll position, so please check the result.",
        )).with_data(json!({"scroll":"wheel"})))
    }
}
