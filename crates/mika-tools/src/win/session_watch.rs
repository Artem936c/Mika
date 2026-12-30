//! Keep all COM interfaces on the registering MTA thread. The callbacks
//! only flip a flag. The owner dropping its watch unregisters the sink.
use super::audio::find_session;
use crate::live_widgets::player::{ChangeWatch, Channel};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc,
};
use windows::core::{implement, BOOL, GUID, PCWSTR};
use windows::Win32::Media::Audio::{
    AudioSessionDisconnectReason, AudioSessionState, AudioSessionStateExpired, IAudioSessionEvents,
    IAudioSessionEvents_Impl,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

/// Used only for our own scoped volume writes, never for the system mixer,
/// other desktop tools, a user slider or a third-party audio client.
pub(super) const CONTEXT: GUID = GUID::from_u128(0xe195ab22_2442_48b0_b7e5_a1e21d75be2a);

#[implement(IAudioSessionEvents)]
struct Watch(Arc<AtomicBool>);
impl Watch {
    fn mark(&self) {
        self.0.store(true, Ordering::Release);
    }
}

#[allow(non_snake_case)]
impl IAudioSessionEvents_Impl for Watch_Impl {
    fn OnSimpleVolumeChanged(
        &self,
        _: f32,
        _: BOOL,
        source: *const GUID,
    ) -> windows::core::Result<()> {
        // SAFETY: the endpoint passes a context valid for this callback, or null.
        if unsafe { source.as_ref() } != Some(&CONTEXT) {
            self.mark();
        }
        Ok(())
    }
    fn OnChannelVolumeChanged(
        &self,
        _: u32,
        _: *const f32,
        _: u32,
        _: *const GUID,
    ) -> windows::core::Result<()> {
        self.mark();
        Ok(())
    }
    fn OnStateChanged(&self, state: AudioSessionState) -> windows::core::Result<()> {
        if state == AudioSessionStateExpired {
            self.mark();
        }
        Ok(())
    }
    fn OnSessionDisconnected(&self, _: AudioSessionDisconnectReason) -> windows::core::Result<()> {
        self.mark();
        Ok(())
    }
    fn OnGroupingParamChanged(&self, _: *const GUID, _: *const GUID) -> windows::core::Result<()> {
        self.mark();
        Ok(())
    }
    fn OnDisplayNameChanged(&self, _: &PCWSTR, _: *const GUID) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnIconPathChanged(&self, _: &PCWSTR, _: *const GUID) -> windows::core::Result<()> {
        Ok(())
    }
}

pub(super) fn monitor(expected: Channel) -> Result<ChangeWatch, String> {
    let changed = Arc::new(AtomicBool::new(false));
    let watch = changed.clone();
    let (started, wait) = mpsc::sync_channel(1);
    let (stop, done) = mpsc::channel();
    std::thread::Builder::new()
        .name("Mika audio watch".into())
        .spawn(move || {
            // SAFETY: initialized on a fresh thread; release all interfaces
            // before the balanced CoUninitialize on the same thread.
            unsafe {
                if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
                    return;
                }
                if let Ok((ctl, _)) = find_session(&expected) {
                    let sink: IAudioSessionEvents = Watch(watch.clone()).into();
                    if ctl.RegisterAudioSessionNotification(&sink).is_ok() {
                        if started.send(()).is_ok() {
                            let _ = done.recv();
                        }
                        let _ = ctl.UnregisterAudioSessionNotification(&sink);
                    }
                }
                watch.store(true, Ordering::Release);
                CoUninitialize();
            }
        })
        .map_err(|_| "monitor")?;
    wait.recv_timeout(std::time::Duration::from_secs(2))
        .map_err(|_| "monitor")?;
    Ok(ChangeWatch::new(changed, Some(stop)))
}
