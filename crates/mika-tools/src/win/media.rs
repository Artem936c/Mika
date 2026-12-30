//! Media keys and the system media session ("what is playing").

use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSessionManager as SessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as PlaybackStatus,
};
use windows::Win32::System::Com::COINIT_MULTITHREADED;

use super::with_com;
use crate::live_widgets::player::{Stream, Switch};
use crate::sys::{Media, MediaAction, Track};
use windows::Media::Control::GlobalSystemMediaTransportControlsSession as Session;

pub struct WinMedia;

fn media_key(action: MediaAction) -> u16 {
    match action {
        MediaAction::Next => 0xB0,
        MediaAction::Previous => 0xB1,
        MediaAction::Stop => 0xB2,
        MediaAction::PlayPause => 0xB3,
    }
}

/// `Spotify.exe` or `Yandex.Music_abc!App` as a short program name.
fn app_name(id: &str) -> String {
    let head = id.split('!').next().unwrap_or(id);
    let head = head.split('_').next().unwrap_or(head);
    head.trim_end_matches(".exe")
        .trim_end_matches(".EXE")
        .to_string()
}

fn current() -> windows::core::Result<Option<Track>> {
    let manager = SessionManager::RequestAsync()?.join()?;
    // No session: the call fails with a null result.
    let Ok(session) = manager.GetCurrentSession() else {
        return Ok(None);
    };
    let props = session.TryGetMediaPropertiesAsync()?.join()?;
    let title = props.Title()?.to_string();
    if title.trim().is_empty() {
        return Ok(None);
    }
    let playing = session
        .GetPlaybackInfo()
        .and_then(|i| i.PlaybackStatus())
        .is_ok_and(|s| s == PlaybackStatus::Playing);
    Ok(Some(Track {
        title,
        artist: props.Artist().map(|a| a.to_string()).unwrap_or_default(),
        app: session
            .SourceAppUserModelId()
            .map(|a| app_name(&a.to_string()))
            .unwrap_or_default(),
        playing,
    }))
}

fn list() -> windows::core::Result<Vec<(Stream, Session)>> {
    let manager = SessionManager::RequestAsync()?.join()?;
    let sessions = manager.GetSessions()?;
    let mut out = vec![];
    let total = sessions.Size()?;
    if total > 64 {
        return Err(windows::core::Error::from_hresult(
            windows::Win32::Foundation::E_FAIL,
        ));
    }
    for i in 0..total {
        let session = sessions.GetAt(i)?;
        let id = session.SourceAppUserModelId()?.to_string();
        let props = session.TryGetMediaPropertiesAsync()?.join()?;
        let title = props.Title()?.to_string();
        let artist = props.Artist().map(|s| s.to_string()).unwrap_or_default();
        let playing = session.GetPlaybackInfo()?.PlaybackStatus()? == PlaybackStatus::Playing;
        out.push((
            Stream {
                app: app_name(&id),
                id,
                title,
                artist,
                playing,
            },
            session,
        ));
    }
    Ok(out)
}
impl Media for WinMedia {
    fn streams(&self) -> Result<Vec<Stream>, String> {
        with_com(COINIT_MULTITHREADED, || {
            list()
                .map(|rows| rows.into_iter().map(|(s, _)| s).collect())
                .map_err(|_| "media".to_string())
        })
    }
    fn switch(&self, expected: &Stream, action: Switch) -> Result<(), String> {
        let expected = expected.clone();
        with_com(COINIT_MULTITHREADED, move || {
            let mut choices = list()
                .map_err(|_| "media")?
                .into_iter()
                .filter(|(s, _)| s.id.eq_ignore_ascii_case(&expected.id));
            let (stream, session) = choices.next().ok_or("changed")?;
            if choices.next().is_some() || stream != expected {
                return Err("changed".into());
            }
            crate::devices::ensure_control()?;
            let issued = match action {
                Switch::Pause if stream.playing => session.TryPauseAsync(),
                Switch::Play if !stream.playing => session.TryPlayAsync(),
                Switch::Next => session.TrySkipNextAsync(),
                Switch::Previous => session.TrySkipPreviousAsync(),
                _ => return Err("changed".into()),
            };
            if issued.and_then(|op| op.join()).unwrap_or(false) {
                Ok(())
            } else {
                Err("unsupported".into())
            }
        })
    }

    fn control(&self, action: MediaAction) -> Result<(), String> {
        super::input::media_key(media_key(action))
    }

    fn now_playing(&self) -> Result<Option<Track>, String> {
        with_com(COINIT_MULTITHREADED, || {
            current().map_err(|e| format!("Windows не отдал сведения о плеере: {}", e.message()))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_name_is_short() {
        assert_eq!(app_name("Spotify.exe"), "Spotify");
        assert_eq!(app_name("Yandex.Music_abc123!App"), "Yandex.Music");
        assert_eq!(app_name("chrome"), "chrome");
    }
}
