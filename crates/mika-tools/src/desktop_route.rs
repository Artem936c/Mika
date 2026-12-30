//! Choice of a control method and lifetime of a foreground input step.

use crate::observation::{FrameId, Observation, WindowScope};
use crate::ui::UiEnv;
use crate::util::failed;
use mika_core::control::{ActionKind, Admission, InputLease};
use mika_core::tools::ToolError;
use mika_core::work_order::{current, Goal, Phase};

#[derive(Clone, Copy, Debug, Default)]
pub struct Capabilities {
    pub node: Option<u32>,
    pub background: bool,
    /// True only when independently known reliable and free of physical input.
    pub direct: bool,
    pub search: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    Blocked,
    Background,
    Direct,
    AskFocus,
}

fn requires_background(goal: &Goal) -> bool {
    goal.background_only
}

pub fn route(goal: &Goal, obs: &Observation, caps: Capabilities) -> Route {
    let node = caps.node.and_then(|n| obs.nodes.iter().find(|v| v.n == n));
    if caps.node.is_some() && !node.is_some_and(|n| n.enabled) {
        return Route::Blocked;
    }
    if goal.no_search && (caps.search || node.is_some_and(|n| search_label(&n.name))) {
        return Route::Blocked;
    }
    if caps.background && node.is_some() {
        return Route::Background;
    }
    if caps.direct {
        return Route::Direct;
    }
    if requires_background(goal) {
        return Route::Blocked;
    }
    Route::AskFocus
}

pub(crate) fn search_label(s: &str) -> bool {
    let text = s.to_lowercase();
    ["поиск", "найти", "search", "find", "ctrl+f"]
        .iter()
        .any(|q| text.contains(q))
}

pub(crate) fn search_keys(keys: &[u16]) -> bool {
    keys.contains(&0x72) // F3
        || (keys.contains(&0x11) && keys.iter().any(|k| matches!(k, 0x45 | 0x46 | 0x4b | 0x4c)))
        || (keys.contains(&0x5b) && keys.contains(&0x53))
}

pub(crate) fn verified(windows: &dyn crate::sys::Windows, id: u64) -> Result<(), ToolError> {
    if let Some(c) = current() {
        let granted = c
            .orders
            .source(c.stamp, id)
            .ok_or_else(|| failed("Нет доступа к выбранному окну."))?;
        if crate::observation::probe(windows, id).as_ref() != Some(&granted) {
            return Err(failed("Выбранное окно изменилось. Нужна новая проверка."));
        }
    }
    Ok(())
}

pub(crate) async fn focus(
    windows: &std::sync::Arc<dyn crate::sys::Windows>,
    id: u64,
    reason: &str,
) -> Result<Option<InputLease>, ToolError> {
    let lease = if let Some(ctx) = current() {
        verified(&**windows, id)?;
        if ctx.goal().is_none_or(|g| requires_background(&g)) {
            return Err(failed("Поручение допускает только фоновое действие."));
        }
        let target = ctx
            .orders
            .source(ctx.stamp, id)
            .ok_or(ToolError::Cancelled)?
            .id;
        let result = ctx.orders.request_focus(ctx.stamp, target, reason).await;
        ctx.progress(Phase::Doing);
        result.map_err(|_| failed("Доступ к мыши и фокусу не предоставлен."))?;
        ctx.orders
            .settle_input(ctx.stamp)
            .await
            .map_err(|_| ToolError::Cancelled)?;
        verified(&**windows, id)?;
        Some(
            ctx.orders
                .share(ctx.stamp, target)
                .map_err(|_| failed("Общий ввод недоступен."))?,
        )
    } else {
        None
    };
    crate::sys::focus(windows, id).await.map_err(failed)?;
    verified(&**windows, id)?;
    if lease.is_some() && windows.foreground().is_none_or(|w| w.id != id) {
        return Err(failed("Не удалось проверить фокус выбранного окна."));
    }
    Ok(lease)
}

/// Capture the target geometry before any wait. The option is empty only in
/// the legacy, out-of-session API. Never downgrade a missing permission.
pub(crate) struct Step<'a> {
    env: &'a UiEnv,
    id: u64,
    window: Option<(WindowScope, FrameId)>,
}

impl<'a> Step<'a> {
    pub fn prepare(env: &'a UiEnv, id: u64) -> Result<Self, ToolError> {
        let window = if current().is_some() {
            let scope = WindowScope::granted(env, id, None).map_err(|e| failed(e.to_string()))?;
            let frame = scope.verify().map_err(|e| failed(e.to_string()))?;
            Some((scope, frame))
        } else {
            None
        };
        Ok(Self { env, id, window })
    }

    pub fn verify(&self) -> Result<(), ToolError> {
        if let Some((scope, frame)) = &self.window {
            scope.unchanged(frame).map_err(|e| failed(e.to_string()))?;
        }
        Ok(())
    }

    pub fn method(&self, search: bool) -> Result<(), ToolError> {
        if let Some((scope, _)) = &self.window {
            let ctx = current().ok_or(ToolError::Cancelled)?;
            let action = if search {
                ActionKind::Search(scope.source.id)
            } else {
                ActionKind::Window(scope.source.id)
            };
            if ctx.orders.admit(ctx.stamp.task_id, ctx.stamp.epoch, action) != Admission::Allowed {
                return Err(failed("Способ действия запрещён поручением."));
            }
        }
        self.verify()
    }

    /// Re-read numbered controls before acting. An index left over from a
    /// different window, order or revision is never interpreted as a new one.
    pub async fn node(&self, n: u32, numbered: bool) -> Result<(), ToolError> {
        let Some((_, frame)) = &self.window else {
            return Ok(());
        };
        let old = self
            .env
            .previous(self.id)
            .and_then(|tree| tree.into_iter().find(|v| v.n == n));
        if numbered && old.is_none() {
            return Err(failed("Прочитай окно заново перед выбором номера."));
        }
        let nodes = self.env.tree(self.id).await?;
        self.verify()?;
        let observed = Observation {
            frame: frame.clone(),
            nodes,
            text: None,
        };
        let found = observed.nodes.iter().find(|node| node.n == n);
        if old.as_ref().is_some_and(|node| found != Some(node)) {
            return Err(failed("Элемент изменился. Нужен новый выбор."));
        }
        let goal = current()
            .and_then(|c| c.goal())
            .ok_or(ToolError::Cancelled)?;
        let caps = Capabilities {
            node: Some(n),
            background: true,
            ..Default::default()
        };
        if route(&goal, &observed, caps) != Route::Background {
            return Err(failed(
                "Этот элемент недоступен или способ действия запрещён поручением.",
            ));
        }
        Ok(())
    }

    pub async fn same_node(&self, n: u32, rect: crate::sys::Rect) -> Result<(), ToolError> {
        if self.window.is_none() {
            return Ok(());
        }
        self.node(n, true).await?;
        let ui = self.env.ui.clone();
        let id = self.id;
        let now =
            tokio::task::spawn_blocking(mika_core::work_order::captured(move || ui.rect(id, n)))
                .await
                .map_err(|e| failed(e.to_string()))?
                .map_err(failed)?;
        self.verify()?;
        if now != rect {
            return Err(failed("Элемент сдвинулся. Прочитай окно заново."));
        }
        Ok(())
    }

    /// Carry the original frame and any numbered targets across the blocking
    /// OS call. A fresh control identity is compared after hover, including the
    /// second press of a double click. No superseded future may start a click.
    pub async fn pointer(
        &self,
        hit: crate::pointer::Hit,
        motion: crate::pointer::Motion,
        end: Option<(u32, crate::sys::Rect)>,
        cancel: &tokio_util::sync::CancellationToken,
    ) -> Result<(), ToolError> {
        use crate::pointer::{Hit, Motion};
        let destination = match (motion, end) {
            (Motion::Drag(p), Some(node)) if self.window.is_some() && hit.node.is_some() => {
                Some(Hit::new(p, Some(node)))
            }
            (Motion::Drag(_), _) | (_, Some(_)) => {
                return Err(failed("Нужны два проверенных элемента одного окна."))
            }
            _ => None,
        };
        self.ready(Some(hit.point))?;
        let id = self.id;
        let window = self.window.clone();
        let env = self.env.clone();
        let expires = cancel.child_token();
        let _stop = expires.clone().drop_guard();
        tokio::task::spawn_blocking(mika_core::work_order::captured(move || {
            let step = Step {
                env: &env,
                id,
                window,
            };
            let ready = |target: Hit| -> Result<(), String> {
                if expires.is_cancelled() {
                    return Err("Управление остановлено.".into());
                }
                step.ready(Some(target.point)).map_err(|e| e.to_string())
            };
            let inspect = |target: Hit| {
                ready(target)?;
                let proof = step
                    .window
                    .as_ref()
                    .map(|_| env.ui.hit(id, target))
                    .transpose()?;
                ready(target)?;
                Ok::<_, String>(proof)
            };
            let before = inspect(hit)?;
            let after = destination.map(inspect).transpose()?;
            ready(hit)?;
            env.input.pointer(hit.point, motion, &mut |point| {
                let same = if point == hit.point {
                    inspect(hit)? == before
                } else if let Some(target) = destination.filter(|t| t.point == point) {
                    Some(inspect(target)?) == after
                } else {
                    false
                };
                if !same {
                    return Err("Элемент под указателем изменился. Прочитай окно заново.".into());
                }
                Ok(())
            })
        }))
        .await
        .map_err(|e| failed(e.to_string()))?
        .map_err(failed)
    }

    /// Request focus before touching the foreground. The returned lease lasts
    /// only for the action, including awaits, and is dropped on cancellation.
    pub async fn foreground(&self, reason: &str) -> Result<Option<InputLease>, ToolError> {
        self.verify()?;
        let lease = focus(&self.env.windows, self.id, reason).await?;
        self.ready(None)?;
        Ok(lease)
    }

    pub fn ready(&self, point: Option<(i32, i32)>) -> Result<(), ToolError> {
        let Some((scope, frame)) = &self.window else {
            return Ok(());
        };
        self.verify()?;
        let ctx = current().ok_or(ToolError::Cancelled)?;
        let target = scope.source.id;
        if ctx.orders.admit(
            ctx.stamp.task_id,
            ctx.stamp.epoch,
            ActionKind::Shared(target),
        ) != Admission::Allowed
        {
            return Err(ToolError::Cancelled);
        }
        let bounds = frame.bounds;
        if self
            .env
            .windows
            .foreground()
            .is_none_or(|w| w.id != self.id)
            || point.is_some_and(|(x, y)| {
                x < bounds.x
                    || x >= bounds.x.saturating_add(bounds.w)
                    || y < bounds.y
                    || y >= bounds.y.saturating_add(bounds.h)
                    || !self.env.windows.owns_point(self.id, x, y)
            })
        {
            ctx.orders.pause_order(ctx.stamp);
            return Err(failed(
                "Цель закрыта другим окном или фокус изменился. Ввод на паузе.",
            ));
        }
        Ok(())
    }
}

/// SendInput uses 16-bit absolute coordinates. Aim at the pixel's centre
/// and reject any point the virtual desktop cannot represent exactly.
#[cfg(any(windows, test))]
pub(crate) fn absolute_axis(x: i32, origin: i32, size: i32) -> Option<i32> {
    let p = i64::from(x) - i64::from(origin);
    let len = i64::from(size);
    if !(0..len).contains(&p) {
        return None;
    }
    let v = (p * 65536 + 32768) / len;
    (v * len / 65536 == p && v < 65536).then_some(v as i32)
}

/// Captures the caller's authority before crossing into the COM worker.
/// A timeout only bounds the waiting thread. Re-check on the worker too.
#[cfg(any(windows, test))]
pub(crate) struct QueuedAction {
    indicators: bool,
    owner: Option<mika_core::work_order::OrderContext>,
    window: Option<u64>,
    source: Option<mika_core::work_order::WindowSource>,
    focus: bool,
    until: std::time::Instant,
}

#[cfg(any(windows, test))]
impl QueuedAction {
    pub fn new(window: Option<u64>, focus: bool, wait: std::time::Duration) -> Self {
        let owner = current();
        let source = owner
            .as_ref()
            .and_then(|c| c.orders.source(c.stamp, window?));
        Self {
            owner,
            window,
            source,
            focus,
            indicators: false,
            until: std::time::Instant::now() + wait,
        }
    }

    /// This constructor is only used for a read-only, non-caching UIA scan.
    pub fn indicators(id: u64, wait: std::time::Duration) -> Self {
        let mut action = Self::new(Some(id), false, wait);
        action.indicators = true;
        action.source = action
            .owner
            .as_ref()
            .and_then(|c| c.orders.field_source(c.stamp))
            .filter(|s| s.id.handle == id);
        action
    }

    #[cfg(windows)]
    pub fn stamp(&self) -> Option<mika_core::work_order::Stamp> {
        self.owner.as_ref().map(|c| c.stamp)
    }

    pub fn check(&self, windows: &dyn crate::sys::Windows) -> Result<(), String> {
        const DENIED: &str = "Срок действия шага истёк или цель изменилась.";
        if std::time::Instant::now() >= self.until {
            return Err(DENIED.into());
        }
        let Some(ctx) = &self.owner else {
            return if self.indicators {
                Err(DENIED.into())
            } else {
                Ok(())
            };
        };
        let Some(id) = self.window else {
            // This one query only returns whether a password field is active.
            return ctx.goal().map(|_| ()).ok_or_else(|| DENIED.to_owned());
        };
        let target = self.source.as_ref().ok_or(DENIED)?;
        let action = if self.focus {
            ActionKind::Shared(target.id)
        } else {
            ActionKind::Window(target.id)
        };
        if crate::observation::probe(windows, id).as_ref() != Some(target)
            || self.focus && windows.foreground().is_none_or(|w| w.id != id)
            || (if self.indicators {
                !ctx.orders.is_field_source(ctx.stamp, target)
            } else {
                ctx.orders.source(ctx.stamp, id).as_ref() != Some(target)
                    || ctx.orders.admit(ctx.stamp.task_id, ctx.stamp.epoch, action)
                        != Admission::Allowed
            })
            || std::time::Instant::now() >= self.until
        {
            return Err(DENIED.into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sys::{Rect, UiNode, WindowInfo};
    use crate::testing::{Fake, Fakes};
    use std::sync::Arc;

    #[test]
    fn virtual_coordinates_are_inside_the_exact_target_pixel_or_refused() {
        for (start, extent) in [(-1920, 4480), (-720, 2160), (0, 1536), (0, 1)] {
            for x in start..start + extent {
                let normalized = absolute_axis(x, start, extent).unwrap();
                assert!((0..=65535).contains(&normalized));
                assert_eq!(
                    i64::from(normalized) * i64::from(extent) / 65536,
                    i64::from(x - start)
                );
            }
            assert_eq!(absolute_axis(start - 1, start, extent), None);
            assert_eq!(absolute_axis(start + extent, start, extent), None);
        }
        assert_eq!(absolute_axis(0, 0, 0), None);
    }

    #[tokio::test]
    async fn a_dequeued_action_cannot_run_after_stop_or_timeout_or_on_the_next_revision() {
        use mika_core::work_order::{OrderContext, Scope, WorkOrders};
        let f = Arc::new(Fakes::default());
        let sys = Fake(f.clone());
        let w = WindowInfo {
            id: 11,
            title: "Книга".into(),
            process: "edit.exe".into(),
        };
        f.windows.lock().push(w.clone());
        f.window_bounds.lock().insert(
            w.id,
            Rect {
                x: 0,
                y: 0,
                w: 800,
                h: 600,
            },
        );
        let source = crate::observation::select(&sys, &w).unwrap();
        let orders = WorkOrders::new(mika_core::EventBus::new(16));
        let id = orders.begin(Goal::new("заполни"), Scope::default());
        let stamp = orders.stamp(id).unwrap();
        assert!(orders.allow_source(stamp, source));
        let context = OrderContext {
            orders: orders.clone(),
            stamp,
        };
        let action = context
            .during(async {
                assert!(
                    QueuedAction::new(Some(w.id), false, std::time::Duration::ZERO)
                        .check(&sys)
                        .is_err()
                );
                assert!(
                    QueuedAction::new(Some(w.id), true, std::time::Duration::from_secs(5))
                        .check(&sys)
                        .is_err()
                );
                QueuedAction::new(Some(w.id), false, std::time::Duration::from_secs(5))
            })
            .await;
        assert!(action.check(&sys).is_ok());
        f.windows.lock()[0].title = "Другая книга".into();
        assert!(action.check(&sys).is_err());
        f.windows.lock()[0].title.clone_from(&w.title);
        assert!(orders.pause_order(stamp));
        assert!(action.check(&sys).is_err());
        orders.stop_control();
        assert!(action.check(&sys).is_err());
    }

    #[test]
    fn a_long_goal_keeps_background_only_even_after_the_display_cutoff() {
        for s in ["не меняй фокус", "только в фоне", "background only"] {
            assert!(requires_background(&Goal::new(&format!(
                "{} {s}",
                "поручение ".repeat(25)
            ))));
        }
    }
    #[test]
    fn visible_background_action_wins_and_prohibited_search_is_never_a_fallback() {
        let f = Arc::new(Fakes::default());
        let sys = Arc::new(Fake(f.clone()));
        let w = WindowInfo {
            id: 32,
            title: "Документ".into(),
            process: "edit.exe".into(),
        };
        f.windows.lock().push(w.clone());
        f.window_bounds.lock().insert(
            w.id,
            Rect {
                x: 0,
                y: 0,
                w: 800,
                h: 600,
            },
        );
        f.tree.lock().push(UiNode {
            n: 1,
            name: "Готово".into(),
            enabled: true,
            ..Default::default()
        });
        let source = crate::observation::select(&*sys, &w).unwrap();
        let scope = WindowScope::new(sys.clone(), sys, None, source);
        let obs = crate::observation::observe(&scope, None).unwrap();
        let goal = Goal::new("без поиска");
        let mut caps = Capabilities {
            node: Some(1),
            background: true,
            direct: true,
            search: false,
        };
        assert_eq!(route(&goal, &obs, caps), Route::Background);
        caps.search = true;
        assert_eq!(route(&goal, &obs, caps), Route::Blocked);
        caps.search = false;
        caps.node = Some(8);
        assert_eq!(route(&goal, &obs, caps), Route::Blocked);
        caps.node = Some(1);
        caps.background = false;
        assert_eq!(route(&goal, &obs, caps), Route::Direct);
        caps.direct = false;
        assert_eq!(route(&goal, &obs, caps), Route::AskFocus);
        assert_eq!(
            route(&Goal::new("только в фоне"), &obs, caps),
            Route::Blocked
        );
        assert!(search_keys(&[0x11, 0x46]));
        assert!(!search_keys(&[0x28]));
    }
}
