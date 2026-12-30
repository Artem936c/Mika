//! Reusable work areas, without reusable window permissions. The client
//! sees an ordinal for a capture, never a Windows handle, path or command.
use crate::sys::{Rect, Windows};
use crate::ToolEnv;
use mika_core::policy::{RuleDecision, RuleStore};
use mika_core::work_order::{captured, current, LocalRequest, WindowSource, WorkOrders};
pub use mika_core::workplace::{Layout, Mode, Slot};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::time::{Duration, Instant};

pub type Area = [i32; 4];
const UNITS: i32 = 10000;
const LIMIT: usize = 32;
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct Display {
    pub id: String,
    pub full: Area,
    pub work: Area,
    pub scale: u16,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub source: WindowSource,
    pub frame: Area,
    pub movable: bool,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct PlacementPlan {
    pub screen: usize,
    pub frame: Area,
    pub fallback: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Error {
    Invalid,
    Changed,
    Duplicate,
    Unavailable,
    Blocked,
    Busy,
    Stopped,
    Storage,
    NoFocus,
    NoWindow,
}
type Result<T> = std::result::Result<T, Error>;

fn checked(r: Area) -> bool {
    let [x, y, w, h] = r;
    w > 0
        && h > 0
        && w <= 1_000_000
        && h <= 1_000_000
        && x.checked_add(w).is_some()
        && y.checked_add(h).is_some()
}
fn inside(f: Area, w: Area) -> bool {
    checked(f) && checked(w) && (0..2).all(|i| f[i] >= w[i] && f[i] + f[i + 2] <= w[i] + w[i + 2])
}
fn mul(x: i32, a: i32, b: i32) -> i32 {
    ((i64::from(x) * i64::from(a) + i64::from(b) / 2) / i64::from(b)) as i32
}
fn fractions(frame: Area, work: Area) -> Area {
    let mut result = [0; 4];
    for i in 0..2 {
        let length = frame[i + 2].min(work[i + 2]);
        let offset = frame[i]
            .saturating_sub(work[i])
            .clamp(0, work[i + 2] - length);
        let width = mul(length, UNITS, work[i + 2]).clamp(1, UNITS);
        result[i] = mul(offset, UNITS, work[i + 2]).min(UNITS - width);
        result[i + 2] = width;
    }
    result
}
fn valid(s: &Display) -> bool {
    !s.id.is_empty()
        && s.id.len() <= 256
        && inside(s.work, s.full)
        && (50..=1000).contains(&s.scale)
}
fn digest(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}
fn is_program(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 256
        && !name.contains(['\\', '/', ':'])
        && !name.chars().any(char::is_control)
}
pub fn save(name: &str, mode: Mode, screens: &[Display], windows: &[Candidate]) -> Result<Layout> {
    let name = name.trim();
    if name.is_empty()
        || name.chars().count() > 60
        || name.chars().any(char::is_control)
        || windows.is_empty()
        || windows.len() > LIMIT
        || !screens.iter().all(valid)
    {
        return Err(Error::Invalid);
    }
    let mut ids = HashSet::new();
    let mut slots = Vec::new();
    for w in windows {
        if !ids.insert(w.source.id.handle)
            || !checked(w.frame)
            || !is_program(&w.source.process)
            || w.source.title.is_empty()
        {
            return Err(Error::Invalid);
        }
        let s = screens
            .iter()
            .find(|s| s.full == w.source.display)
            .ok_or(Error::Changed)?;
        slots.push(Slot {
            process: w.source.process.clone(),
            caption_hash: digest(&w.source.title),
            display: s.id.clone(),
            units: fractions(w.frame, s.work),
        });
    }
    Ok(Layout {
        name: name.to_owned(),
        mode,
        slots,
    })
}
/// A temporarily missing display only affects this preview. Neither the
/// saved display nor the work-area fractions are overwritten.
pub fn restore_layout(saved: &Layout, screens: &[Display]) -> Vec<PlacementPlan> {
    if screens.is_empty()
        || !screens.iter().all(valid)
        || saved.slots.len() > LIMIT
        || saved
            .slots
            .iter()
            .any(|s| !is_program(&s.process) || !inside(s.units, [0, 0, UNITS, UNITS]))
    {
        return vec![];
    }
    saved
        .slots
        .iter()
        .map(|slot| {
            let found = screens.iter().position(|s| s.id == slot.display);
            let screen = found.unwrap_or_default();
            let work = screens[screen].work;
            let mut frame = [0; 4];
            for i in 0..2 {
                let size = mul(slot.units[i + 2], work[i + 2], UNITS).clamp(1, work[i + 2]);
                frame[i] = work[i] + mul(slot.units[i], work[i + 2], UNITS).min(work[i + 2] - size);
                frame[i + 2] = size;
            }
            PlacementPlan {
                screen,
                frame,
                fallback: found.is_none(),
            }
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Ready,
    Choose,
    Launch,
    Unavailable,
}

#[derive(Debug, Clone, Serialize)]
pub struct Plan {
    pub process: String,
    #[serde(flatten)]
    pub placement: PlacementPlan,
    pub status: Status,
    pub candidate: Option<usize>,
}

// A saved basename is data. Only these program identifiers can select an
// app, always via the same native resolver as open_app, without arguments.
fn program(process: &str) -> Option<&'static str> {
    match process {
        "notepad.exe" => Some("notepad"),
        "mspaint.exe" => Some("paint"),
        "calculatorapp.exe" | "calculator.exe" | "calc.exe" => Some("calculator"),
        "telegram.exe" => Some("telegram"),
        "snippingtool.exe" => Some("snippingtool.exe"),
        "taskmgr.exe" => Some("taskmgr.exe"),
        _ => None,
    }
}
fn same_program(p: &str, other: &str) -> bool {
    p.eq_ignore_ascii_case(other) || program(p).is_some_and(|s| program(other) == Some(s))
}

pub fn resolve(
    layout: &Layout,
    screens: &[Display],
    live: &[Candidate],
    running: &[String],
) -> Vec<Plan> {
    let mut launches = HashSet::new();
    let mut assigned = HashSet::new();
    restore_layout(layout, screens)
        .into_iter()
        .zip(&layout.slots)
        .map(|(placement, slot)| {
            let mut same = live
                .iter()
                .enumerate()
                .filter(|(_, w)| w.source.process == slot.process);
            let mut exact = same
                .clone()
                .filter(|(_, w)| digest(&w.source.title) == slot.caption_hash && w.movable);
            let mut candidate = None;
            let status = if let Some((i, _)) = exact.next() {
                let unique = layout
                    .slots
                    .iter()
                    .filter(|other| {
                        other.process == slot.process && other.caption_hash == slot.caption_hash
                    })
                    .count()
                    == 1;
                if unique && exact.next().is_none() && assigned.insert(i) {
                    candidate = Some(i);
                    Status::Ready
                } else {
                    Status::Choose
                }
            } else if same.any(|(_, w)| w.movable) {
                Status::Choose
            } else if running.iter().any(|p| same_program(p, &slot.process))
                || live
                    .iter()
                    .any(|w| same_program(&w.source.process, &slot.process))
            {
                Status::Unavailable
            } else if program(&slot.process).is_some_and(|p| launches.insert(p)) {
                Status::Launch
            } else {
                Status::Unavailable
            };
            Plan {
                process: slot.process.clone(),
                placement,
                status,
                candidate,
            }
        })
        .collect()
}

fn check_rule(env: &ToolEnv, tool: &str, scope: &str) -> Result<()> {
    match RuleStore::new(env.db.clone()).find(tool, scope) {
        Ok(None | Some(RuleDecision::Allow)) => Ok(()),
        _ => Err(Error::Blocked),
    }
}
fn area(r: Rect) -> Area {
    [r.x, r.y, r.w, r.h]
}
fn rect([x, y, w, h]: Area) -> Rect {
    Rect { x, y, w, h }
}
fn still(windows: &dyn Windows, w: &Candidate) -> bool {
    let id = w.source.id.handle;
    crate::observation::probe(windows, id).as_ref() == Some(&w.source)
        && windows.surface(id).map(area) == Some(w.frame)
        && windows.repositionable(id) == w.movable
}

#[derive(Deserialize, Clone, Copy)]
#[serde(deny_unknown_fields)]
pub struct Pick {
    pub slot: usize,
    pub candidate: usize,
}
/// A single-use review, scoped to one desktop and one stop generation.
pub struct Capture {
    pub screens: Vec<Display>,
    pub live: Vec<Candidate>,
    running: Vec<String>,
    request: LocalRequest,
    until: Instant,
}
impl Capture {
    pub fn new(env: &ToolEnv, orders: &WorkOrders) -> Result<Self> {
        Self::scan(env, orders.queue_local())
    }
    pub fn scan(env: &ToolEnv, request: LocalRequest) -> Result<Self> {
        if !request.is_current() {
            return Err(Error::Stopped);
        }
        let windows = &*env.windows;
        let screens = windows.work_areas();
        if screens.is_empty() || !screens.iter().all(valid) {
            return Err(Error::Unavailable);
        }
        let mut running = env
            .sensors
            .processes()
            .map_err(|_| Error::Unavailable)?
            .into_iter()
            .map(|p| p.name)
            .collect::<Vec<_>>();
        let mut live = vec![];
        let own = crate::own_process();
        for info in windows.list() {
            if !request.is_current() {
                return Err(Error::Stopped);
            }
            running.push(info.process.clone());
            if live.len() >= 96
                || info.process.eq_ignore_ascii_case(&own)
                || !is_program(&info.process)
                || check_rule(env, "list_windows", &info.process).is_err()
            {
                continue;
            }
            let Ok(source) = crate::observation::select(windows, &info) else {
                continue;
            };
            if source.id.pid == std::process::id()
                || !screens.iter().any(|s| s.full == source.display)
            {
                continue;
            }
            if let Some(frame) = windows.surface(info.id).map(area).filter(|r| checked(*r)) {
                live.push(Candidate {
                    source,
                    frame,
                    movable: windows.repositionable(info.id),
                });
            }
        }
        if !request.is_current() {
            return Err(Error::Stopped);
        }
        Ok(Self {
            screens,
            live,
            running,
            request,
            until: Instant::now() + Duration::from_secs(120),
        })
    }
    pub fn plan(&self, layout: &Layout) -> Vec<Plan> {
        resolve(layout, &self.screens, &self.live, &self.running)
    }
    pub fn current(&self, env: &ToolEnv) -> bool {
        self.until > Instant::now()
            && self.request.is_current()
            && env.windows.work_areas() == self.screens
    }
    pub fn layout(&self, name: &str, mode: Mode, indices: &[usize]) -> Result<Layout> {
        if !self.request.is_current() || self.until <= Instant::now() || indices.len() > LIMIT {
            return Err(Error::Changed);
        }
        let selected = indices
            .iter()
            .map(|i| self.live.get(*i).cloned().ok_or(Error::Invalid))
            .collect::<Result<Vec<_>>>()?;
        save(name, mode, &self.screens, &selected)
    }
    pub fn validate(&self, env: &ToolEnv, indices: &[usize]) -> Result<()> {
        if !self.current(env)
            || indices.len() > LIMIT
            || !indices
                .iter()
                .all(|i| self.live.get(*i).is_some_and(|w| still(&*env.windows, w)))
        {
            return Err(Error::Changed);
        }
        Ok(())
    }
    pub async fn focus(self, env: &ToolEnv, index: usize) -> Result<()> {
        self.validate(env, &[index])?;
        let w = &self.live[index];
        check_rule(env, "focus_window", &w.source.process)?;
        self.request
            .run("Перейти к окну", async {
                let ctx = current().ok_or(Error::Stopped)?;
                if !ctx.orders.allow_source(ctx.stamp, w.source.clone()) {
                    return Err(Error::Stopped);
                }
                let _lease = crate::desktop_route::focus(
                    &env.windows,
                    w.source.id.handle,
                    "Показать выбранное окно",
                )
                .await
                .map_err(|_| Error::NoFocus)?;
                Ok(())
            })
            .await
            .ok_or(Error::Stopped)?
    }
}

impl Capture {
    pub fn previous(&self, layout: &Layout, picks: &[Pick]) -> Result<Layout> {
        let indices = picks.iter().map(|p| p.candidate).collect::<Vec<_>>();
        self.layout("↶", layout.mode, &indices)
    }

    /// Picks only bind ordinal pairs shown in this specific review. Target
    /// coordinates, executable names and window identities stay server-side.
    pub async fn arrange(self, env: &ToolEnv, layout: &Layout, picks: Vec<Pick>) -> Result<Layout> {
        self.arrange_guarded(env, layout, picks, |_| {}).await
    }

    /// Preserve the old undo history on denial, timeout, an invalid mapping
    /// or a no-op. Once the first move starts, even a partial outcome may
    /// require an undo, including cancellation during a native call.
    pub async fn arrange_guarded(
        self,
        env: &ToolEnv,
        layout: &Layout,
        picks: Vec<Pick>,
        on_write: impl FnOnce(&Layout) + Send + 'static,
    ) -> Result<Layout> {
        let plan = self.plan(layout);
        let undo = self.previous(layout, &picks)?;
        let mut unique = HashSet::new();
        let mut steps = vec![];
        for p in picks {
            let target = plan.get(p.slot).ok_or(Error::Invalid)?;
            let w = self.live.get(p.candidate).ok_or(Error::Invalid)?;
            if !w.movable || !unique.insert(p.slot) || w.source.process != target.process {
                return Err(Error::Invalid);
            }
            steps.push((w.clone(), target.placement));
        }
        let host = env.clone();
        let displays = self.screens;
        let until = self.until;
        self.request
            .run("Расставить выбранные окна", async move {
                let work = move || {
                    let ctx = current().ok_or(Error::Stopped)?;
                    let windows = &*host.windows;
                    if Instant::now() >= until || windows.work_areas() != displays {
                        return Err(Error::Changed);
                    }
                    // Check the entire list before touching the first window.
                    for (w, _) in &steps {
                        check_rule(&host, "arrange_window", &w.source.process)?;
                        if !still(windows, w) {
                            return Err(Error::Changed);
                        }
                        if !ctx.orders.allow_source(ctx.stamp, w.source.clone()) {
                            return Err(Error::Stopped);
                        }
                    }
                    let first = steps.first().ok_or(Error::Invalid)?.0.source.id;
                    let _watch = ctx
                        .orders
                        .watch_intervention(ctx.stamp, first)
                        .map_err(|_| Error::Busy)?;
                    let mut undo_start = Some(on_write);
                    for (w, p) in steps {
                        check_rule(&host, "arrange_window", &w.source.process)?;
                        if windows.work_areas() != displays || !still(windows, &w) {
                            return Err(Error::Changed);
                        }
                        let id = w.source.id;
                        if !ctx.orders.can_access(ctx.stamp, id, false) {
                            return Err(Error::Stopped);
                        }
                        if w.frame != p.frame {
                            if let Some(record) = undo_start.take() {
                                record(&undo);
                            }
                            if !ctx.orders.can_access(ctx.stamp, id, false) {
                                return Err(Error::Stopped);
                            }
                            if !windows.reposition(id.handle, rect(w.frame), rect(p.frame)) {
                                return Err(Error::Changed);
                            }
                        }
                        let same = crate::observation::probe(windows, id.handle).is_some_and(|s| {
                            s.id == id && s.process == w.source.process && s.title == w.source.title
                        });
                        if !same || windows.surface(id.handle).map(area) != Some(p.frame) {
                            return Err(Error::Changed);
                        }
                    }
                    Ok(undo)
                };
                tokio::task::spawn_blocking(captured(work))
                    .await
                    .map_err(|_| Error::Unavailable)?
            })
            .await
            .ok_or(Error::Stopped)?
    }

    /// Explicit separate "open and let it take focus" click. A successful
    /// launch never grants access to whichever window appears next.
    pub async fn launch(self, env: &ToolEnv, layout: &Layout, slot: usize) -> Result<()> {
        let row = self
            .plan(layout)
            .into_iter()
            .nth(slot)
            .ok_or(Error::Invalid)?;
        if row.status != Status::Launch || !self.current(env) {
            return Err(Error::Changed);
        }
        let host = env.clone();
        self.request
            .run("Открыть программу", async move {
                tokio::task::spawn_blocking(captured(move || {
                    let app = program(&row.process).ok_or(Error::Blocked)?;
                    let opener = crate::apps::OpenAppTool::with_start_menu(host.launcher.clone());
                    let (label, target) = opener.resolve(app).ok_or(Error::NoWindow)?;
                    for name in [app, &row.process, &label, &target] {
                        check_rule(&host, "open_app", name)?;
                    }
                    let active = host.sensors.processes().map_err(|_| Error::Unavailable)?;
                    if active.iter().any(|p| same_program(&p.name, &row.process))
                        || host
                            .windows
                            .list()
                            .iter()
                            .any(|w| same_program(&w.process, &row.process))
                    {
                        return Err(Error::Changed);
                    }
                    if current().and_then(|c| c.goal()).is_none() {
                        return Err(Error::Stopped);
                    }
                    host.launcher
                        .open(&target, None)
                        .map_err(|_| Error::Unavailable)
                }))
                .await
                .map_err(|_| Error::Unavailable)?
            })
            .await
            .ok_or(Error::Stopped)?
    }
}

#[cfg(test)]
mod tests;
