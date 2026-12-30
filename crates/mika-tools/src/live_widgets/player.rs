//! Session-specific transport and reversible volume. IDs and raw audio
//! levels remain in the process and never enter the widget configuration.
use super::{LiveError, Result};
use crate::sys::Volume;
use serde::{Deserialize, Serialize};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::Sender,
    Arc,
};

#[derive(Clone, Debug, PartialEq)]
pub struct Channel {
    pub instance: String,
    pub process: String,
    pub pid: u32,
    pub gain: f32,
    pub muted: bool,
}
impl Channel {
    pub fn percent(&self) -> u8 {
        (self.gain * 100.).round() as u8
    }
    fn valid(&self) -> bool {
        !self.instance.is_empty()
            && self.pid != 0
            && (0.0..=1.0).contains(&self.gain)
            && dedicated(&self.process).is_some()
    }
}
/// A shared endpoint (e.g. video meeting + music tab) is never safe to duck.
/// Only exact names for dedicated players are eligible for automatic changes.
fn dedicated(input: &str) -> Option<&'static str> {
    let id = input.to_ascii_lowercase();
    let stem = id.strip_suffix(".exe").unwrap_or(&id);
    match stem {
        "spotify" | "spotifyab.spotifymusic" => "spotify",
        "vlc" | "videolan.vlc" => "vlc",
        "wmplayer" => "wmplayer",
        "music.ui" => "music.ui",
        "microsoft.media.player" | "microsoft.zunemusic" => "microsoft.media.player",
        "aimp" | "aimp64" => "aimp",
        "foobar2000" => "foobar2000",
        "musicbee" => "musicbee",
        "itunes" | "appleinc.itunes" => "itunes",
        "applemusic" | "appleinc.applemusic" => "applemusic",
        "yandexmusic" | "yandex.music" | "yandex music" => "yandexmusic",
        "mpv" => "mpv",
        "mpc-hc64" | "mpc-hc" => "mpc-hc",
        "potplayermini64" | "potplayermini" => "potplayer",
        _ => return None,
    }
    .into()
}

pub struct ChangeWatch {
    touched: Arc<AtomicBool>,
    // The worker unregisters the native callback when the last sender drops.
    _stop: Option<Sender<()>>,
}
impl ChangeWatch {
    pub fn new(touched: Arc<AtomicBool>, stop: Option<Sender<()>>) -> Self {
        Self {
            touched,
            _stop: stop,
        }
    }
    pub fn changed(&self) -> bool {
        self.touched.load(Ordering::Acquire)
    }
    pub fn signal(&self) -> Arc<AtomicBool> {
        self.touched.clone()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Stream {
    #[serde(skip)]
    pub id: String,
    pub app: String,
    pub title: String,
    pub artist: String,
    pub playing: bool,
}
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Switch {
    Play,
    Pause,
    Next,
    Previous,
}

#[derive(Clone, Serialize)]
pub struct Player {
    #[serde(flatten)]
    pub stream: Stream,
    pub transport: bool,
    pub level: Option<u8>,
    pub muted: bool,
    #[serde(skip)]
    pub channel: Option<Channel>,
}
fn unique_channel<'a>(audio: &'a [Channel], program: &str) -> Option<&'a Channel> {
    let key = dedicated(program)?;
    let mut matches = audio.iter().filter(|c| dedicated(&c.process) == Some(key));
    let first = matches.next()?;
    (first.valid() && matches.next().is_none()).then_some(first)
}
pub fn players(sources: &[Stream], audio: &[Channel]) -> Vec<Player> {
    sources
        .iter()
        .take(24)
        .map(|s| {
            let distinct = !s.id.is_empty()
                && sources
                    .iter()
                    .filter(|x| x.id.eq_ignore_ascii_case(&s.id))
                    .count()
                    == 1;
            let unique = distinct
                && sources
                    .iter()
                    .filter(|x| dedicated(&x.app) == dedicated(&s.app))
                    .count()
                    == 1;
            let channel = unique
                .then(|| unique_channel(audio, &s.app))
                .flatten()
                .cloned();
            Player {
                stream: s.clone(),
                transport: distinct,
                level: channel.as_ref().map(Channel::percent),
                muted: channel.as_ref().is_some_and(|c| c.muted),
                channel,
            }
        })
        .collect()
}

pub struct Receipt {
    before: Channel,
    applied: Channel,
    watch: ChangeWatch,
}
impl Receipt {
    pub fn program(&self) -> &str {
        &self.before.process
    }
    pub fn changed(&self) -> bool {
        self.watch.changed()
    }
}
fn same(mixer: &dyn Volume, expected: &Channel) -> Result<bool> {
    let routes = mixer.audio_sessions().map_err(|_| LiveError::NoSource)?;
    Ok(unique_channel(&routes, &expected.process) == Some(expected))
}
fn adjust(mixer: &dyn Volume, channel: &Channel, percent: u8) -> Result<Receipt> {
    if !channel.valid() || percent > 100 || channel.muted || percent == channel.percent() {
        return Err(LiveError::Input);
    }
    if !same(mixer, channel)? {
        return Err(LiveError::Changed);
    }
    let watch = mixer
        .monitor_session(channel)
        .map_err(|_| LiveError::Changed)?;
    if watch.changed() || !same(mixer, channel)? {
        return Err(LiveError::Changed);
    }
    let gain = f32::from(percent) / 100.0;
    let applied = mixer
        .change_session(channel, gain, &watch)
        .map_err(|_| LiveError::Changed)?;
    let expected = Channel {
        gain,
        ..channel.clone()
    };
    if applied != expected || watch.changed() {
        return Err(LiveError::Changed);
    }
    Ok(Receipt {
        before: channel.clone(),
        applied,
        watch,
    })
}
pub fn set_level(mixer: &dyn Volume, channel: &Channel, percent: u8) -> Result<()> {
    adjust(mixer, channel, percent).map(drop)
}
pub fn lower_for_call(mixer: &dyn Volume, channel: &Channel, percent: u8) -> Result<Receipt> {
    if percent >= channel.percent() {
        return Err(LiveError::Input);
    }
    adjust(mixer, channel, percent)
}
pub fn restore_volume_if_unchanged(mixer: &dyn Volume, receipt: Receipt) -> Result<bool> {
    let Receipt {
        before,
        applied,
        watch,
    } = receipt;
    if watch.changed() || !same(mixer, &applied)? || watch.changed() {
        return Ok(false);
    }
    let outcome = mixer
        .change_session(&applied, before.gain, &watch)
        .map_err(|_| LiveError::Changed)?;
    Ok(!watch.changed() && outcome == before)
}

/// Kept inside the same work order until the call ends. Dropping the
/// receiver, pressing Escape twice or changing a rule cannot trigger a write.
pub async fn restore_when_released(
    mixer: Arc<dyn Volume>,
    receipt: Receipt,
    release: tokio::sync::oneshot::Receiver<()>,
    permit: impl FnOnce(&str) -> bool + Send + 'static,
) -> Result<bool> {
    if release.await.is_err() {
        return Ok(false);
    }
    tokio::task::spawn_blocking(mika_core::work_order::captured(move || {
        if !permit(receipt.program())
            || !mika_core::work_order::current().is_some_and(|c| c.claim_control())
        {
            return Ok(false);
        }
        restore_volume_if_unchanged(&*mixer, receipt)
    }))
    .await
    .map_err(|_| LiveError::Changed)?
}
