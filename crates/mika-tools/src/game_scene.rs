//! Two explicit local reads of a player-selected area. The first proposes
//! a mark, the second checks it before any hint can use it. No game input.
use crate::{
    grid::Picture,
    observation::{self, FrameId, WindowScope},
    ToolEnv,
};
use mika_core::{
    companion::not_a_game,
    playthrough::{Cue, Fault},
    work_order::{captured, current, LocalRequest, WindowSource, WorkOrders},
};
use serde::Serialize;
use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};
#[cfg(test)]
mod tests;
mod zone;
pub use zone::{Probe, Zone};
type Result<T> = std::result::Result<T, Fault>;
const TTL: Duration = Duration::from_secs(45);

fn nonce() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}
#[derive(Serialize)]
pub struct Choice {
    pub token: u64,
    pub process: String,
    pub title: String,
    pub width: i32,
    pub height: i32,
}
struct Target {
    source: WindowSource,
    frame: FrameId,
}
fn metadata(env: &ToolEnv, source: &WindowSource) -> WindowScope {
    WindowScope::new(env.windows.clone(), env.ui.clone(), None, source.clone())
}
#[derive(Default)]
pub struct Picker {
    list: Vec<(u64, Target)>,
    ready: Option<(Instant, LocalRequest)>,
}
impl Picker {
    pub fn list(&mut self, env: &ToolEnv, orders: &WorkOrders) -> Vec<Choice> {
        *self = Self::default();
        if !orders.control_available() || !env.shared.screen_enabled.load(Ordering::Acquire) {
            return vec![];
        }
        self.ready = Some((Instant::now(), orders.queue_local()));
        let mut names = Vec::new();
        for w in env.windows.list().into_iter().take(96) {
            if w.process.trim().is_empty()
                || w.process.eq_ignore_ascii_case(&crate::own_process())
                || not_a_game(&w.process)
            {
                continue;
            }
            let Ok(source) = observation::select(&*env.windows, &w) else {
                continue;
            };
            if source.id.pid == std::process::id() {
                continue;
            }
            let Ok(frame) = metadata(env, &source).verify() else {
                continue;
            };
            let token = nonce();
            names.push(Choice {
                token,
                title: w.title,
                process: w.process,
                width: frame.bounds.w,
                height: frame.bounds.h,
            });
            self.list.push((token, Target { source, frame }));
        }
        names
    }
    pub fn take(&mut self, id: u64, probe: Probe) -> Result<Reading> {
        let i = self
            .list
            .iter()
            .position(|(n, _)| *n == id)
            .ok_or(Fault::Window)?;
        let target = self.list.swap_remove(i).1;
        self.list.clear();
        let (at, permit) = self.ready.take().ok_or(Fault::Stopped)?;
        if at.elapsed() >= TTL || !permit.is_current() {
            return Err(Fault::Window);
        }
        probe.area(target.frame.bounds)?;
        Ok(Reading {
            target,
            permit,
            probe,
            previous: None,
        })
    }
}

#[derive(Serialize)]
pub struct Evidence {
    pub probe: Probe,
    pub cue: Cue,
    pub x: u8,
    pub y: u8,
    /// Present only while awaiting a separate owner decision.
    pub ticket: Option<u64>,
}
pub struct Observation {
    target: Target,
    probe: Probe,
    mark: zone::Mark,
    at: Instant,
    ticket: Option<u64>,
}
impl Observation {
    pub fn evidence(&self) -> Evidence {
        Evidence {
            probe: self.probe.clone(),
            cue: self.mark.cue,
            x: self.mark.x,
            y: self.mark.y,
            ticket: self.ticket,
        }
    }
    pub fn pending(&self) -> bool {
        self.ticket.is_some()
    }
    /// Metadata only. The heartbeat never requests another frame.
    pub fn current(&self, env: &ToolEnv) -> bool {
        self.at.elapsed() < TTL
            && env.shared.screen_enabled.load(Ordering::Acquire)
            && metadata(env, &self.target.source)
                .unchanged(&self.target.frame)
                .is_ok()
    }
    pub fn recheck(self, ticket: u64, orders: &WorkOrders) -> Result<Reading> {
        if self.ticket != Some(ticket) || self.at.elapsed() >= TTL {
            return Err(Fault::Stale);
        }
        Ok(Reading {
            target: self.target,
            probe: self.probe,
            permit: orders.queue_local(),
            previous: Some((self.mark, self.at)),
        })
    }
}

pub struct Reading {
    target: Target,
    probe: Probe,
    permit: LocalRequest,
    previous: Option<(zone::Mark, Instant)>,
}
impl Reading {
    pub async fn look(
        self,
        env: &ToolEnv,
        still: impl Fn() -> bool + Send + 'static,
    ) -> Result<Observation> {
        let Self {
            target,
            permit,
            probe,
            previous,
        } = self;
        let env = env.clone();
        if !permit.is_current() || !still() {
            return Err(Fault::Stopped);
        }
        permit
            .run(&mika_core::i18n::tr("game.observe"), async move {
                let order = current().ok_or(Fault::Stopped)?;
                if !order.orders.watch_field(order.stamp, target.source.clone()) {
                    return Err(Fault::Stopped);
                }
                tokio::task::spawn_blocking(captured(move || {
                    let scope = WindowScope::field_pixels(&env, target.source.clone());
                    let active = || {
                        if !order.is_live() || !still() {
                            return Err(Fault::Stopped);
                        }
                        if !env.shared.screen_enabled.load(Ordering::Acquire) {
                            return Err(Fault::Screen);
                        }
                        if previous.is_some_and(|(_, at)| at.elapsed() >= TTL) {
                            return Err(Fault::Stale);
                        }
                        scope.unchanged(&target.frame).map_err(|_| Fault::Window)
                    };
                    let area = probe.area(target.frame.bounds)?;
                    active()?;
                    let png = env
                        .screen
                        .fragment(target.source.id.handle, target.frame.bounds, area)
                        .map_err(|_| Fault::Window)?;
                    active()?;
                    // Never allocate or recognise a widened or malformed fragment.
                    let src = png::Decoder::new(std::io::Cursor::new(&png))
                        .read_info()
                        .map_err(|_| Fault::Screen)?;
                    if src.info().width != area.w as u32 || src.info().height != area.h as u32 {
                        return Err(Fault::Screen);
                    }
                    let picture = crate::grid::decode(&png).ok_or(Fault::Screen)?;
                    active()?;
                    let words = env.screen.ocr_words(&png).map_err(|_| Fault::Screen)?;
                    active()?;
                    let mark = probe.recognize(&picture, &words).ok_or(Fault::Unknown)?;
                    active()?;
                    if previous.is_some_and(|(prior, _)| !prior.matches(mark)) {
                        return Err(Fault::Unknown);
                    }
                    Ok(Observation {
                        target,
                        probe,
                        mark,
                        at: Instant::now(),
                        ticket: previous.is_none().then(nonce),
                    })
                }))
                .await
                .map_err(|_| Fault::Stopped)?
            })
            .await
            .ok_or(Fault::Stopped)?
    }
}

fn label(text: &str) -> Option<Cue> {
    if text.len() > 96 || text.chars().any(char::is_control) {
        return None;
    }
    let word = text.trim().to_lowercase().replace('ё', "е");
    Some(match word.trim_matches(['◆', '·', '•', ' ']) {
        "маяк" | "beacon" | "lighthouse" => Cue::Beacon,
        "отражение" | "reflection" => Cue::Reflection,
        "лестница" | "ladder" | "stairs" => Cue::Ladder,
        "рычаг" | "переключатель" | "lever" | "switch" => Cue::Switch,
        "мост" | "bridge" => Cue::Bridge,
        "дверь" | "двери" | "door" => Cue::Door,
        "карта" | "map" => Cue::Map,
        "следы" | "footprints" => Cue::Footprints,
        "веревка" | "rope" => Cue::Rope,
        "ключ" | "key" => Cue::Key,
        "лагерь" | "camp" => Cue::Camp,
        "дневник" | "journal" => Cue::Journal,
        _ => return None,
    })
}

// Only describe the visible light pattern. Do not infer a lighthouse,
// location or objective from the pixels. Require several separated horizontal
// glints on a broad cool background and a warm source higher in the frame.
fn glints(image: &Picture) -> Option<zone::Mark> {
    let w = image.width as usize;
    let h = image.height as usize;
    if w < 200 || h < 140 || w * h * 3 != image.rgb.len() {
        return None;
    }
    let sample = |x: usize, y: usize| {
        let i = (y * w + x) * 3;
        let a = &image.rgb[i..i + 3];
        (a[0], a[1], a[2])
    };
    let warm = |(r, g, b): (u8, u8, u8)| r > 231 && g > 174 && r.saturating_sub(b) > 48;
    let mut source = 0;
    let mut water = 0;
    let mut trail = 0;
    let mut streaks = 0;
    let (mut center_x, mut center_y) = (0u64, 0u64);
    let step = h / 260 + 1;
    for y in h / 12..h * 9 / 10 {
        let mut run = 0;
        let mut widest = 0;
        for x in w / 14..w * 13 / 14 {
            let (r, g, b) = sample(x, y);
            if y < h / 2 {
                source += usize::from(warm((r, g, b)));
                continue;
            }
            if r < 112 && b > r.saturating_add(21) && b > g {
                water += 1
            }
            if warm((r, g, b))
                && sample(x, y - step).1.saturating_add(40) < g
                && sample(x, y + step).1.saturating_add(40) < g
            {
                trail += 1;
                center_x += x as u64;
                center_y += y as u64;
                run += 1;
                widest = widest.max(run);
            } else {
                run = 0;
            }
        }
        if widest > w / 220 {
            streaks += 1;
        }
    }
    let area = w * h;
    (source > area / 3500 && water > area / 12 && trail > area / 1800 && streaks > h / 42).then(
        || zone::Mark {
            cue: Cue::Glints,
            x: (center_x * 100 / trail as u64 / w as u64) as u8,
            y: (center_y * 100 / trail as u64 / h as u64) as u8,
        },
    )
}
