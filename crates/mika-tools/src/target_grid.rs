//! Local visual guides and a single explicitly chosen action. Seeing the
//! grid never issues an input lease or reads pixels. Actual clicks use the
//! same per-order gate, window verification and foreground lease as ui_click.
use crate::desktop_route::Step;
use crate::observation::{overlap, probe};
use crate::sys::{MouseButton, Rect, WindowInfo, Windows};
use crate::ui::UiEnv;
use crate::util::failed;
use async_trait::async_trait;
use mika_core::gate::Approval;
use mika_core::llm::ToolSpec;
use mika_core::target_grid::scroll::{Destination, Gesture, RegionInfo};
use mika_core::target_grid::{Area, Frame, Guide, Intent, Mark, Mode, Point, Request, Tag};
use mika_core::tools::{spec, Assessment, RiskLevel, Tool, ToolError, ToolOutput};
use mika_core::work_order::{captured, current, OrderContext, WindowId};
use serde_json::{json, Value};
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

mod scroll;
#[cfg(test)]
mod tests;

pub struct TargetGridTool(pub UiEnv);

fn msg(ru: &'static str, en: &'static str) -> &'static str {
    if mika_core::i18n::lang() == mika_core::i18n::Lang::En {
        en
    } else {
        ru
    }
}
fn stale() -> ToolError {
    failed(msg(
        "Разметка изменилась или скрыта. Попроси показать её ещё раз.",
        "The guide changed or closed. Ask me to show it again.",
    ))
}
fn as_area(r: Rect) -> Area {
    Area {
        x: r.x,
        y: r.y,
        w: r.w,
        h: r.h,
    }
}
fn rect(a: Area) -> Rect {
    Rect {
        x: a.x,
        y: a.y,
        w: a.w,
        h: a.h,
    }
}

pub(crate) fn layout(windows: &dyn Windows, monitor: Rect) -> Vec<(WindowId, Area)> {
    let own = crate::own_process();
    let mut visible: Vec<_> = windows
        .list()
        .into_iter()
        .filter(|w| w.process != own)
        .filter_map(|w| {
            let r = windows.bounds(w.id)?;
            if overlap(r, monitor) <= 0 {
                return None;
            }
            let id = windows.identity(w.id)?;
            (id.handle == w.id).then_some((id, as_area(r)))
        })
        .collect();
    visible.sort_unstable_by_key(|(id, _)| id.handle);
    visible
}

/// Only geometry and process identities are needed for the grid. Never
/// poll the accessibility tree or pixels after the user's task finishes.
pub fn unchanged(windows: &dyn Windows, g: &Guide) -> bool {
    let d = &g.frame.display;
    let monitor = rect(d.bounds);
    windows
        .monitor_bounds()
        .get(usize::from(d.id).wrapping_sub(1))
        == Some(&monitor)
        && (windows.monitor_scale(monitor) - d.scale).abs() < 0.001
        && layout(windows, monitor) == g.layout
        && g.source
            .as_ref()
            .is_none_or(|s| probe(windows, s.id.handle).as_ref() == Some(s))
}

fn request(args: &Value) -> Result<(OrderContext, Request), ToolError> {
    if !args.as_object().is_some_and(|m| m.is_empty()) {
        return Err(ToolError::BadArguments(
            "У разметки нет внешних аргументов.".into(),
        ));
    }
    let ctx = current().ok_or(ToolError::Cancelled)?;
    let req = ctx
        .goal()
        .and_then(|g| g.target_request().cloned())
        .ok_or(ToolError::Cancelled)?;
    if req.revision != ctx.orders.targets.revision() {
        return Err(stale());
    }
    Ok((ctx, req))
}

struct Selection {
    window: WindowInfo,
    point: (i32, i32),
    mark: Option<Mark>,
}

impl TargetGridTool {
    fn frame(&self, ctx: &OrderContext, req: &Request) -> Result<Arc<Guide>, ToolError> {
        let book = &ctx.orders.targets;
        let g = book
            .current()
            .filter(|v| v.frame.generation == req.revision)
            .ok_or_else(stale)?;
        if !unchanged(&*self.0.windows, &g) {
            book.dismiss(req.revision);
            return Err(stale());
        }
        if !book.presented(req.revision) {
            return Err(failed(msg(
                "Разметка ещё не появилась на экране. Действие отменено.",
                "The guide is not visible yet. No action was taken.",
            )));
        }
        Ok(g)
    }

    fn grid(&self, id: u8) -> Result<Guide, ToolError> {
        let windows = &*self.0.windows;
        let bounds = windows
            .monitor_bounds()
            .get(usize::from(id).wrapping_sub(1))
            .copied()
            .filter(|r| as_area(*r).zoom(&[1]).is_some())
            .ok_or_else(|| {
                failed(msg(
                    "Этот монитор недоступен. Укажи подключённый экран.",
                    "That monitor is unavailable. Choose a connected display.",
                ))
            })?;
        let scale = windows.monitor_scale(bounds);
        if !(0.5..=8.).contains(&scale) {
            return Err(stale());
        }
        Ok(Guide::grid(
            id,
            as_area(bounds),
            scale,
            layout(windows, bounds),
        ))
    }

    fn selected(&self, ctx: &OrderContext, req: &Request) -> Result<Selection, ToolError> {
        let g = self.frame(ctx, req)?;
        let f = &g.frame;
        let mark = match (f.mode, req.intent) {
            (Mode::Numbers, Intent::Number(n) | Intent::Click(n)) if n > 0 => {
                Some(g.marks.get(usize::from(n - 1)).ok_or_else(stale)?.clone())
            }
            (Mode::Arrow, Intent::Click(0)) => Some(g.marks.first().ok_or_else(stale)?.clone()),
            _ => None,
        };
        let point = if let Some(m) = &mark {
            m.area.center()
        } else {
            match (f.mode, req.intent) {
                (
                    Mode::Point,
                    Intent::Scroll(Gesture {
                        to: Destination::Here,
                        ..
                    }),
                )
                | (Mode::Point, Intent::Click(0)) => {
                    f.point.map(|p| (p.x, p.y)).ok_or_else(stale)?
                }
                (
                    Mode::Grid,
                    Intent::Scroll(Gesture {
                        to: Destination::Cell(n),
                        ..
                    }),
                )
                | (Mode::Grid, Intent::Click(n)) => cell(f, n)?.center(),
                (
                    Mode::Scroll,
                    Intent::Scroll(Gesture {
                        to: Destination::Region(n),
                        ..
                    }),
                ) if n > 0 => g
                    .regions
                    .get(usize::from(n - 1))
                    .ok_or_else(stale)?
                    .area
                    .center(),
                _ => return Err(stale()),
            }
        };
        let w = &*self.0.windows;
        let mut hits = g
            .layout
            .iter()
            .filter(|(id, area)| area.contains(point) && w.owns_point(id.handle, point.0, point.1));
        let Some((id, _)) = hits.next() else {
            return Err(failed(msg(
                "Точка закрыта или за пределами доступного окна.",
                "The point is covered or outside an available window.",
            )));
        };
        if hits.next().is_some()
            || g.source.as_ref().is_some_and(|s| s.id != *id)
            || w.identity(id.handle) != Some(*id)
        {
            return Err(stale());
        }
        let window = w
            .details(id.handle)
            .filter(|v| v.id == id.handle && v.process != self.0.own_process)
            .ok_or_else(stale)?;
        Ok(Selection {
            window,
            point,
            mark,
        })
    }

    async fn numbers(
        &self,
        ctx: &OrderContext,
        req: &Request,
        cancel: &CancellationToken,
    ) -> Result<Guide, ToolError> {
        let sources = ctx.sources();
        let [source] = sources.as_slice() else {
            return Err(ToolError::Cancelled);
        };
        let source = source.clone();
        let id = source.id.handle;
        let step = Step::prepare(&self.0, id)?;
        step.method(false)?;
        let windows = &*self.0.windows;
        let index = windows
            .monitor_bounds()
            .iter()
            .position(|r| [r.x, r.y, r.w, r.h] == source.display)
            .ok_or_else(stale)?;
        if index >= 64 {
            return Err(stale());
        }
        let mut g = self.grid(index as u8 + 1)?;
        let bounds = g
            .layout
            .iter()
            .find_map(|(key, r)| (*key == source.id).then_some(*r))
            .ok_or_else(stale)?;
        if req.intent == Intent::ScrollRegions {
            let regions = self.visible_regions(id, &g, bounds, cancel).await?;
            step.verify()?;
            if regions.is_empty() {
                return Err(failed(msg(
                    "Не вижу областей с доступной прокруткой. Покажи точку через сетку.",
                    "No accessible scroll areas. Show a point using the grid.",
                )));
            }
            g.source = Some(source);
            g.frame.mode = Mode::Scroll;
            g.frame.tags = regions
                .iter()
                .enumerate()
                .map(|(i, r)| Tag {
                    n: i as u8 + 1,
                    area: r.area,
                })
                .collect();
            g.regions = regions;
            return Ok(g);
        }
        let nodes = self.0.tree(id).await?;
        let label = req.label.clone();
        let ui = self.0.ui.clone();
        let display = g.frame.display.bounds;
        let window = self.0.windows.clone();
        let stop = cancel.clone();
        let marks = tokio::task::spawn_blocking(captured(move || {
            let mut items = Vec::new();
            for node in nodes
                .into_iter()
                .filter(|v| {
                    v.n > 0
                        && v.enabled
                        && !v.name.trim().is_empty()
                        && v.name.chars().count() <= 180
                        && matches!(
                            v.role.as_str(),
                            "Button"
                                | "MenuItem"
                                | "CheckBox"
                                | "RadioButton"
                                | "Hyperlink"
                                | "TabItem"
                                | "ComboBox"
                                | "ListItem"
                                | "TreeItem"
                                | "SplitButton"
                                | "Edit"
                        )
                })
                .take(250)
            {
                if stop.is_cancelled() || current().is_none_or(|ctx| ctx.goal().is_none()) {
                    break;
                }
                if let Some(wanted) = &label {
                    let normalized = node
                        .name
                        .to_lowercase()
                        .replace('ё', "е")
                        .split(|c: char| !c.is_alphanumeric())
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(" ");
                    if !matches!(node.role.as_str(), "Button" | "SplitButton")
                        || &normalized != wanted
                    {
                        continue;
                    }
                }
                let Ok(r) = ui.rect(id, node.n) else { continue };
                let a = as_area(r);
                if !a.valid()
                    || !bounds.contains((a.x, a.y))
                    || !display.contains((a.x, a.y))
                    || !bounds.contains((a.x + a.w - 1, a.y + a.h - 1))
                    || !display.contains((a.x + a.w - 1, a.y + a.h - 1))
                {
                    continue;
                }
                let (x, y) = a.center();
                if !window.owns_point(id, x, y) {
                    continue;
                }
                items.push(Mark {
                    n: node.n,
                    role: node.role,
                    name: node.name,
                    area: a,
                });
                if items.len() == 99 {
                    break;
                }
            }
            items
        }))
        .await
        .map_err(|e| failed(e.to_string()))?;
        step.verify()?;
        if marks.is_empty() {
            return Err(failed(msg(
                "Не вижу подходящих элементов. Можно показать сетку.",
                "No matching visible controls. Try the grid.",
            )));
        }
        g.source = Some(source);
        g.frame.mode = if req.intent == Intent::Arrow && marks.len() == 1 {
            Mode::Arrow
        } else {
            Mode::Numbers
        };
        g.frame.tags = marks
            .iter()
            .enumerate()
            .map(|(i, m)| Tag {
                n: i as u8 + 1,
                area: m.area,
            })
            .collect();
        g.marks = marks;
        Ok(g)
    }
    async fn click(
        &self,
        ctx: &OrderContext,
        req: &Request,
        cancel: &CancellationToken,
    ) -> Result<ToolOutput, ToolError> {
        let selection = self.selected(ctx, req)?;
        let id = selection.window.id;
        let step = Step::prepare(&self.0, id)?;
        let p = selection.point;
        let book = &ctx.orders.targets;
        step.method(
            selection
                .mark
                .as_ref()
                .is_some_and(|m| crate::desktop_route::search_label(&m.name)),
        )?;
        if let Some(m) = &selection.mark {
            let fresh = self.0.tree(id).await?;
            if !fresh
                .iter()
                .any(|n| n.n == m.n && n.enabled && n.role == m.role && n.name == m.name)
            {
                book.dismiss(req.revision);
                return Err(stale());
            }
            step.same_node(m.n, rect(m.area)).await?;
        }
        // Claim once. Do not leave a second actionable frame if the result of
        // invoking the element is unknown or the focus prompt is interrupted.
        let g = self.frame(ctx, req)?;
        if cancel.is_cancelled() || !book.dismiss(req.revision) {
            return Err(ToolError::Cancelled);
        }
        let recheck = || {
            if cancel.is_cancelled()
                || !unchanged(&*self.0.windows, &g)
                || !self.0.windows.owns_point(id, p.0, p.1)
            {
                return Err(stale());
            }
            step.verify()
        };
        if let Some(m) = &selection.mark {
            let ui = self.0.ui.clone();
            let n = m.n;
            recheck()?;
            let invoked = tokio::task::spawn_blocking(captured(move || ui.invoke(id, n)))
                .await
                .map_err(|e| failed(e.to_string()))?
                .map_err(failed)?;
            if invoked.is_some() {
                return Ok(ToolOutput::new(msg(
                    "Нажала в фоне. Мышь свободна.",
                    "Pressed in the background. Your mouse is free.",
                )));
            }
        }
        let _lease = step
            .foreground(msg(
                "Для выбранной точки нужен щелчок мыши.",
                "The selected point requires a mouse click.",
            ))
            .await?;
        if let Some(m) = &selection.mark {
            step.same_node(m.n, rect(m.area)).await?
        }
        recheck()?;
        let node = selection.mark.as_ref().map(|m| (m.n, rect(m.area)));
        step.pointer(
            crate::pointer::Hit::new(p, node),
            crate::pointer::Motion::Click(MouseButton::Left, false),
            None,
            cancel,
        )
        .await?;
        Ok(ToolOutput::new(msg(
            "Нажала один раз в выбранной точке.",
            "Clicked the selected point once.",
        )))
    }
}

fn cell(f: &Frame, n: u8) -> Result<Area, ToolError> {
    let mut path = f.path.clone();
    path.push(n);
    f.display.bounds.zoom(&path).ok_or_else(stale)
}

fn update(mut g: Guide, intent: Intent) -> Result<Guide, ToolError> {
    let f = &mut g.frame;
    match (f.mode, intent) {
        (Mode::Grid, Intent::Zoom(n)) => {
            f.path.push(n);
            cell(f, 1).map_err(|_| {
                failed(msg(
                    "Точнее приблизить нельзя. Назови номер для нажатия.",
                    "Maximum zoom. Choose a number to click.",
                ))
            })?;
        }
        (Mode::Grid, Intent::Back) => {
            f.path.pop();
        }
        (Mode::Point, Intent::Back) => {
            f.point = None;
            f.mode = Mode::Grid;
        }
        (Mode::Grid, Intent::Point(n)) => {
            let (x, y) = cell(f, n)?.center();
            f.point = Some(Point { x, y });
            f.mode = Mode::Point;
        }
        _ => return Err(stale()),
    }
    Ok(g)
}

#[async_trait]
impl Tool for TargetGridTool {
    fn spec(&self) -> ToolSpec {
        spec(
            "target_grid",
            "Локальная разметка. Выбор точки доступен только через прямую команду на компьютере.",
            json!({"type":"object","properties":{},"additionalProperties":false}),
        )
    }
    fn assess(&self, args: &Value) -> Result<Assessment, ToolError> {
        let (ctx, req) = request(args)?;
        match req.intent {
            Intent::Numbers | Intent::Arrow | Intent::ScrollRegions => {
                let w = self.0.target(args)?;
                self.0.bind(
                    &w,
                    Assessment::new(
                        RiskLevel::Low,
                        msg("Показать элементы окна", "Show window controls"),
                        &w.title,
                        msg(
                            "Прочитаю доступные элементы локально. Без нажатия.",
                            "Inspect accessible controls locally. No click.",
                        ),
                    ),
                    true,
                )
            }
            Intent::Scroll(gesture) => {
                let s = self.selected(&ctx, &req)?;
                let numbered = matches!(gesture.to, Destination::Region(_));
                let name = if gesture.lines > 0 {
                    msg("Прокрутить вниз", "Scroll down")
                } else {
                    msg("Прокрутить вверх", "Scroll up")
                };
                let hint = if numbered {
                    msg(
                        "Сверю положение списков. Мышь останется свободной.",
                        "I’ll verify the scroll areas without taking the mouse.",
                    )
                } else {
                    msg(
                        "Проверю область под точкой. Для колеса нужно разрешение на общий ввод.",
                        "I’ll check this point. Wheel input requires permission.",
                    )
                };
                self.0.bind(
                    &s.window,
                    Assessment::new(
                        if numbered {
                            RiskLevel::Low
                        } else {
                            RiskLevel::Medium
                        },
                        name,
                        format!(
                            "{} · ({}, {}) × {}",
                            s.window.title,
                            s.point.0,
                            s.point.1,
                            gesture.lines.unsigned_abs()
                        ),
                        hint,
                    ),
                    true,
                )
            }
            Intent::Click(_) | Intent::Number(_) => {
                let s = self.selected(&ctx, &req)?;
                let safe = s
                    .mark
                    .as_ref()
                    .is_some_and(|m| !crate::ui::consequential(&m.name));
                let target = match s.mark {
                    Some(m) => format!("{} · {}", s.window.title, m.name),
                    None => format!("{} · ({}, {})", s.window.title, s.point.0, s.point.1),
                };
                self.0.bind(
                    &s.window,
                    Assessment::new(
                        if safe {
                            RiskLevel::Medium
                        } else {
                            RiskLevel::High
                        },
                        msg("Нажать один раз", "Click once"),
                        target,
                        msg(
                            "Сверю окно и положение цели перед нажатием.",
                            "Check the window and position again before clicking.",
                        ),
                    ),
                    safe,
                )
            }
            _ => {
                if req.intent.needs_frame() && req.intent != Intent::Hide {
                    self.frame(&ctx, &req)?;
                }
                Ok(Assessment::new(
                    RiskLevel::Low,
                    msg("Изменить разметку", "Change guide"),
                    "Windows",
                    msg(
                        "Без снимка экрана и без нажатия.",
                        "No screenshot or click.",
                    ),
                )
                .with_scope("drawing"))
            }
        }
    }
    async fn run(
        &self,
        args: Value,
        _: Approval,
        cancel: CancellationToken,
    ) -> Result<ToolOutput, ToolError> {
        let (ctx, req) = request(&args)?;
        let book = &ctx.orders.targets;
        let until = ctx.control_lifetime();
        if until.is_cancelled() || cancel.is_cancelled() {
            return Err(ToolError::Cancelled);
        }
        let g = match req.intent {
            Intent::Grid(id) => self.grid(id)?,
            Intent::Hide => {
                if !book.dismiss(req.revision) {
                    return Err(stale());
                }
                return Ok(ToolOutput::new(msg("Убрала разметку.", "Guide hidden.")));
            }
            Intent::Numbers | Intent::Arrow | Intent::ScrollRegions => {
                self.numbers(&ctx, &req, &cancel).await?
            }
            Intent::Scroll(gesture) => return self.scroll_once(&ctx, &req, gesture, &cancel).await,
            Intent::Click(_) | Intent::Number(_) => return self.click(&ctx, &req, &cancel).await,
            intent => update((*self.frame(&ctx, &req)?).clone(), intent)?,
        };
        if cancel.is_cancelled() || ctx.goal().is_none() || !unchanged(&*self.0.windows, &g) {
            return Err(stale());
        }
        let reply = match g.frame.mode {
            Mode::Fragment | Mode::Fields => return Err(stale()),
            Mode::Grid => msg(
                "Назови ячейку. Например, «приблизь 7» или «покажи точку 3».",
                "Choose a cell. Try “zoom in 7” or “show point 3”.",
            ),
            Mode::Point | Mode::Arrow => msg(
                "Только показываю. Скажи «сделай», чтобы нажать.",
                "Just pointing. Say “do it” to click.",
            ),
            Mode::Scroll => msg(
                "Назови область и направление. Например, «прокрути область 1 вниз».",
                "Name the area and direction. Try “scroll area 1 down”.",
            ),
            Mode::Numbers => msg(
                "Назови нужный номер, например «нажми номер 1».",
                "Say a number, for example “click number 1”.",
            ),
        };
        book.publish(req.revision, g, until).ok_or_else(stale)?;
        Ok(ToolOutput::new(reply))
    }
}
