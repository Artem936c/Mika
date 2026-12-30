//! Window-only observations. Proof of the source lives locally and is never
//! included in a model response, an event or a persistent permission.

use std::fmt;
use std::sync::Arc;

use mika_core::policy::blind::is_blind_title;
use mika_core::work_order::{current, WindowSource};

use crate::sys::{Rect, Screen, Shot, Ui, UiNode, WindowInfo, Windows};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObserveError {
    Changed,
    Hidden,
    Unconfirmed,
    InvalidFrame,
    Moved,
    Unavailable,
}

impl fmt::Display for ObserveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Changed => "Окно, документ или монитор изменился. Выбери окно ещё раз.",
            Self::Hidden => "Выбранное окно свёрнуто или недоступно.",
            Self::Unconfirmed => "Нет разрешения на чтение этого окна в текущем поручении.",
            Self::InvalidFrame => "Не удалось подтвердить источник снимка. Чтение остановлено.",
            Self::Moved => "Окно переместилось. Нужна новая проверка расположения.",
            Self::Unavailable => "Не удалось прочитать выбранное окно локально.",
        })
    }
}

impl std::error::Error for ObserveError {}

/// Compare using i64 so virtual desktops can extend left and above the primary
/// display. A window spanning monitors belongs to the one covering most of it.
pub(crate) fn overlap(a: Rect, b: Rect) -> i64 {
    let length = |a: i32, w: i32, b: i32, n: i32| {
        let (a, b) = (i64::from(a), i64::from(b));
        ((a + i64::from(w)).min(b + i64::from(n)) - a.max(b)).max(0)
    };
    length(a.x, a.w, b.x, b.w) * length(a.y, a.h, b.y, b.h)
}

/// Clip a visual affordance. Never clamp an input point into a different
/// control. Out-of-bounds input must be rejected independently.
pub(crate) fn clip(a: Rect, bounds: Rect) -> Option<Rect> {
    if overlap(a, bounds) <= 0 {
        return None;
    }
    let x = a.x.max(bounds.x);
    let y = a.y.max(bounds.y);
    let right =
        a.x.saturating_add(a.w)
            .min(bounds.x.saturating_add(bounds.w));
    let bottom =
        a.y.saturating_add(a.h)
            .min(bounds.y.saturating_add(bounds.h));
    (right > x && bottom > y).then(|| Rect {
        x,
        y,
        w: right - x,
        h: bottom - y,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrameId {
    source: WindowSource,
    pub bounds: Rect,
}

fn identify(windows: &dyn Windows, id: u64) -> Result<FrameId, ObserveError> {
    let identity = windows.identity(id).ok_or(ObserveError::Changed)?;
    let info = windows.details(id).ok_or(ObserveError::Changed)?;
    if info.id != id
        || identity.handle != id
        || info.title.trim().is_empty()
        || is_blind_title(&info.title)
    {
        return Err(ObserveError::Changed);
    }
    let bounds = windows.surface(id).ok_or(ObserveError::Hidden)?;
    let monitor = windows
        .monitor_bounds()
        .into_iter()
        .max_by_key(|m| overlap(bounds, *m))
        .filter(|m| overlap(bounds, *m) > 0)
        .ok_or(ObserveError::Hidden)?;
    if windows.identity(id) != Some(identity) {
        return Err(ObserveError::Changed);
    }
    Ok(FrameId {
        source: WindowSource {
            id: identity,
            title: info.title,
            process: info.process,
            display: [monitor.x, monitor.y, monitor.w, monitor.h],
        },
        bounds,
    })
}

/// Fresh source for the local resume command. A paused task has no authority
/// to sample content, so this probe never reads the visual tree or pixels.
pub fn probe(windows: &dyn Windows, id: u64) -> Option<WindowSource> {
    identify(windows, id).ok().map(|s| s.source)
}

/// Resolves metadata only, without reading UI text, capturing or sending pixels.
pub fn select(windows: &dyn Windows, w: &WindowInfo) -> Result<WindowSource, ObserveError> {
    let source = identify(windows, w.id)?.source;
    if w.title != source.title || w.process != source.process {
        return Err(ObserveError::Changed);
    }
    Ok(source)
}

#[derive(Clone)]
pub struct WindowScope {
    field_only: bool,
    owner: Option<mika_core::work_order::OrderContext>,
    windows: Arc<dyn Windows>,
    ui: Arc<dyn Ui>,
    screen: Option<Arc<dyn Screen>>,
    pub source: WindowSource,
}

impl WindowScope {
    pub fn new(
        windows: Arc<dyn Windows>,
        ui: Arc<dyn Ui>,
        screen: Option<Arc<dyn Screen>>,
        source: WindowSource,
    ) -> Self {
        Self {
            field_only: false,
            owner: current(),
            windows,
            ui,
            screen,
            source,
        }
    }

    pub(crate) fn field(env: &crate::ToolEnv, source: WindowSource) -> Self {
        Self {
            field_only: true,
            ..Self::new(env.windows.clone(), env.ui.clone(), None, source)
        }
    }

    pub(crate) fn field_pixels(env: &crate::ToolEnv, source: WindowSource) -> Self {
        Self {
            screen: Some(env.screen.clone()),
            ..Self::field(env, source)
        }
    }
    pub fn granted(
        env: &crate::ui::UiEnv,
        id: u64,
        screen: Option<Arc<dyn Screen>>,
    ) -> Result<Self, ObserveError> {
        let order = current().ok_or(ObserveError::Unconfirmed)?;
        let source = order
            .orders
            .source(order.stamp, id)
            .ok_or(ObserveError::Unconfirmed)?;
        Ok(Self::new(
            env.windows.clone(),
            env.ui.clone(),
            screen,
            source,
        ))
    }

    pub fn verify(&self) -> Result<FrameId, ObserveError> {
        if self.field_only {
            if !self
                .owner
                .as_ref()
                .is_some_and(|ctx| ctx.orders.is_field_source(ctx.stamp, &self.source))
            {
                return Err(ObserveError::Unconfirmed);
            }
        } else if let Some(order) = &self.owner {
            if order
                .orders
                .source(order.stamp, self.source.id.handle)
                .as_ref()
                != Some(&self.source)
            {
                return Err(ObserveError::Unconfirmed);
            }
        }
        let frame = identify(&*self.windows, self.source.id.handle)?;
        if frame.source != self.source {
            return Err(ObserveError::Changed);
        }
        Ok(frame)
    }

    pub fn unchanged(&self, previous: &FrameId) -> Result<(), ObserveError> {
        if self.verify()? != *previous {
            return Err(ObserveError::Moved);
        }
        Ok(())
    }

    /// Reject even a successful capture if size, position or process changed
    /// while the window was painting, before passing bytes to OCR or a model.
    pub fn capture(&self, max_side: u32) -> Result<(FrameId, Shot), ObserveError> {
        let frame = self.verify()?;
        let shot = self
            .screen
            .as_ref()
            .ok_or(ObserveError::Unavailable)?
            .capture(Some(self.source.id.handle), max_side)
            .map_err(|_| ObserveError::InvalidFrame)?;
        self.unchanged(&frame)?;
        let r = frame.bounds;
        let longest = r.w.max(r.h) as u32;
        let factor = if max_side == 0 || max_side >= longest {
            1.0
        } else {
            longest as f32 / max_side as f32
        };
        let dimension = |n: i32| ((n as f32 / factor).round() as u32).max(1);
        if shot.origin != (r.x, r.y)
            || shot.width != dimension(r.w)
            || shot.height != dimension(r.h)
            || shot.factor != factor
            || shot.png.is_empty()
        {
            return Err(ObserveError::InvalidFrame);
        }
        Ok((frame, shot))
    }
}

#[derive(Debug)]
pub struct Observation {
    pub frame: FrameId,
    pub nodes: Vec<UiNode>,
    pub text: Option<String>,
}

/// Prefer visible UIA controls. Only use the isolated surface and local OCR
/// if no controls were readable and screen reading was explicitly enabled.
pub fn observe(
    scope: &WindowScope,
    previous: Option<FrameId>,
) -> Result<Observation, ObserveError> {
    let frame = scope.verify()?;
    if previous.as_ref().is_some_and(|old| *old != frame) {
        return Err(ObserveError::Moved);
    }
    let result = scope.ui.tree(frame.source.id.handle);
    scope.unchanged(&frame)?;
    let nodes = match result {
        Ok(nodes) => nodes,
        Err(_) if scope.screen.is_some() => Vec::new(),
        Err(_) => return Err(ObserveError::Unavailable),
    };
    let readable = nodes.iter().any(|n| {
        !matches!(n.role.as_str(), "Window" | "Pane")
            && (!n.name.trim().is_empty() || !n.value.trim().is_empty())
    });
    let text = if let Some(screen) = scope.screen.as_ref().filter(|_| !readable) {
        let (captured, shot) = scope.capture(0)?;
        if captured != frame {
            return Err(ObserveError::Moved);
        }
        let text = screen
            .ocr(&shot.png)
            .map_err(|_| ObserveError::Unavailable)?;
        scope.unchanged(&frame)?;
        Some(text)
    } else {
        None
    };
    Ok(Observation { frame, nodes, text })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Fake, Fakes};

    const FOREIGN: &str = "НЕ ЧИТАТЬ ЧУЖОЕ ОКНО 729851";

    fn fixture() -> (Arc<Fakes>, WindowScope) {
        let data = Arc::new(Fakes::default());
        let sys = Arc::new(Fake(data.clone()));
        let window = WindowInfo {
            id: 7,
            title: "Отчёт".into(),
            process: "edit.exe".into(),
        };
        data.windows.lock().push(window.clone());
        data.window_bounds.lock().insert(
            7,
            Rect {
                x: 10,
                y: 20,
                w: 480,
                h: 320,
            },
        );
        data.picture.lock().replace((vec![42], 480, 320));
        *data.ocr_text.lock() = "содержимое отчёта".into();
        let source = select(&*sys, &window).unwrap();
        let scope = WindowScope::new(sys.clone(), sys.clone(), Some(sys), source);
        (data, scope)
    }

    #[test]
    fn reused_window_is_not_selected_window() {
        let (data, scope) = fixture();
        // A foreign window fully covers the selected one. Never read the desktop.
        data.windows.lock().insert(
            0,
            WindowInfo {
                id: 3,
                title: FOREIGN.into(),
                process: "notes.exe".into(),
            },
        );
        data.window_bounds.lock().insert(
            3,
            Rect {
                x: 0,
                y: 0,
                w: 800,
                h: 600,
            },
        );
        let first = observe(&scope, None).unwrap();
        assert_eq!(first.text.as_deref(), Some("содержимое отчёта"));
        assert!(!format!("{first:?}").contains(FOREIGN));
        assert_eq!(*data.captures.lock(), vec![Some(7)]);
        // Even the PID, executable, title and rectangle match. This is a new process.
        let mut swapped = scope.source.id;
        swapped.started += 1;
        data.identities.lock().insert(7, swapped);
        data.tree.lock().push(UiNode {
            name: FOREIGN.into(),
            ..Default::default()
        });
        let err = observe(&scope, Some(first.frame)).unwrap_err();
        assert_eq!(err, ObserveError::Changed);
        assert!(!err.to_string().contains(FOREIGN));
        assert_eq!(*data.captures.lock(), vec![Some(7)]);
        assert!(data.ui_calls.lock().is_empty() && data.vision_frames.lock().is_empty());
        assert_eq!(*data.tree_reads.lock(), vec![7]);
        assert_eq!(scope.verify(), Err(ObserveError::Changed));
    }

    #[test]
    fn a_visible_control_needs_no_pixels_and_a_moved_frame_is_stale() {
        let (data, scope) = fixture();
        data.tree.lock().push(UiNode {
            role: "Button".into(),
            name: "OK".into(),
            enabled: true,
            ..Default::default()
        });
        let first = observe(&scope, None).unwrap();
        assert_eq!(first.nodes[0].name, "OK");
        assert!(first.text.is_none() && data.captures.lock().is_empty());
        data.window_bounds.lock().get_mut(&7).unwrap().x += 5;
        assert_eq!(
            observe(&scope, Some(first.frame)).unwrap_err(),
            ObserveError::Moved
        );
        let next = observe(&scope, None).unwrap();
        data.windows.lock()[0].title = "Другой документ".into();
        assert_eq!(
            observe(&scope, Some(next.frame)).unwrap_err(),
            ObserveError::Changed
        );
    }

    #[test]
    fn highlight_is_limited_to_the_target_on_a_negative_origin_display() {
        let bounds = Rect {
            x: -1300,
            y: 10,
            w: 600,
            h: 400,
        };
        assert_eq!(
            clip(
                Rect {
                    x: -1310,
                    y: 5,
                    w: 60,
                    h: 80
                },
                bounds
            ),
            Some(Rect {
                x: -1300,
                y: 10,
                w: 50,
                h: 75
            })
        );
        assert!(clip(
            Rect {
                x: 10,
                y: 5,
                w: 60,
                h: 80
            },
            bounds
        )
        .is_none());
        assert!(clip(
            Rect {
                x: -1300,
                y: 5,
                w: 60,
                h: 0
            },
            bounds
        )
        .is_none());
    }

    #[test]
    fn rejected_frames_do_not_fall_back_to_desktop_capture() {
        let (data, scope) = fixture();
        data.picture.lock().replace((vec![0], 1920, 1080));
        assert_eq!(
            observe(&scope, None).unwrap_err(),
            ObserveError::InvalidFrame
        );
        assert_eq!(*data.captures.lock(), vec![Some(7)]);
        data.window_bounds.lock().clear();
        assert_eq!(observe(&scope, None).unwrap_err(), ObserveError::Hidden);
        assert_eq!(*data.captures.lock(), vec![Some(7)]);
    }
}
