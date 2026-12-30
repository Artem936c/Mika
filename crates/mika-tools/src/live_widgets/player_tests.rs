use super::player::*;
use parking_lot::Mutex;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

struct Mixer {
    channels: Mutex<Vec<Channel>>,
    changed: Arc<AtomicBool>,
}
impl Mixer {
    fn new() -> Self {
        Self {
            channels: Mutex::new(vec![
                channel("vlc", 1, 0.8231),
                channel("spotify", 2, 0.9),
                channel("teams", 3, 0.6),
            ]),
            changed: Arc::new(AtomicBool::new(false)),
        }
    }
}
impl crate::sys::Volume for Mixer {
    fn get(&self) -> Result<(u8, bool), String> {
        panic!()
    }
    fn set(&self, _: u8) -> Result<(), String> {
        panic!()
    }
    fn set_mute(&self, _: bool) -> Result<(), String> {
        panic!()
    }
    fn audio_sessions(&self) -> Result<Vec<Channel>, String> {
        Ok(self.channels.lock().clone())
    }
    fn monitor_session(&self, _: &Channel) -> Result<ChangeWatch, String> {
        Ok(ChangeWatch::new(self.changed.clone(), None))
    }
    fn change_session(
        &self,
        expected: &Channel,
        gain: f32,
        watch: &ChangeWatch,
    ) -> Result<Channel, String> {
        if watch.changed() {
            return Err("manual".into());
        }
        let mut mix = self.channels.lock();
        let current = mix.iter_mut().find(|p| *p == expected).unwrap();
        current.gain = gain;
        Ok(current.clone())
    }
}

fn channel(name: &str, pid: u32, gain: f32) -> Channel {
    Channel {
        instance: format!("instance {pid}"),
        process: format!("{name}.exe"),
        pid,
        gain,
        muted: false,
    }
}
fn stream(name: &str) -> Stream {
    Stream {
        id: format!("{name}.exe"),
        app: name.into(),
        title: format!("{name} track"),
        artist: "artist".into(),
        playing: true,
    }
}

#[test]
fn live_widgets_respect_manual_changes() {
    for (change, expected) in [
        ("none", 0.8231),
        ("manual", 0.35),
        ("identity", 0.2),
        ("mute", 0.2),
        ("back", 0.2),
        ("disconnected", 0.2),
    ] {
        let mixer = Mixer::new();
        let initial = mixer.channels.lock().clone();
        let receipt = lower_for_call(&mixer, &initial[0], 20).unwrap();
        assert_eq!(mixer.channels.lock()[0].gain, 0.2);
        {
            let mut mix = mixer.channels.lock();
            match change {
                "manual" => mix[0].gain = 0.35,
                "identity" => mix[0].instance = "new".into(),
                "mute" => mix[0].muted = true,
                "back" => mixer.changed.store(true, Ordering::Release),
                "disconnected" => {
                    mix.remove(0);
                }
                _ => {}
            }
        }
        let restored = restore_volume_if_unchanged(&mixer, receipt).unwrap();
        assert_eq!(restored, change == "none");
        let mix = mixer.channels.lock();
        if change != "disconnected" {
            assert_eq!(mix[0].gain, expected);
        }
        assert_eq!(&mix[mix.len() - 2..], &initial[1..]);
    }
}

#[test]
fn two_players_a_call_and_same_app_ambiguity_never_guess_a_channel() {
    let mixer = Mixer::new();
    let mut audio = mixer.channels.lock().clone();
    let mut sources = vec![
        stream("vlc"),
        stream("spotify"),
        stream("teams"),
        stream("chrome"),
    ];
    audio.push(channel("chrome", 4, 0.7));
    let choices = players(&sources, &audio);
    assert_eq!(choices.len(), 4);
    assert_eq!(choices[0].channel.as_ref().unwrap().process, "vlc.exe");
    assert_eq!(choices[1].channel.as_ref().unwrap().process, "spotify.exe");
    assert!(choices[2].channel.is_none() && choices[3].channel.is_none());
    assert!(lower_for_call(&mixer, &audio[2], 10).is_err());
    assert!(lower_for_call(&mixer, &audio[0], 90).is_err());
    audio.push(channel("vlc", 5, 0.2));
    sources.push(stream("spotify"));
    let choices = players(&sources, &audio);
    assert!(choices[0].channel.is_none());
    assert!(choices[1].channel.is_none() && !choices[1].transport);
    assert_eq!(mixer.channels.lock()[0].gain, 0.8231);
}

#[tokio::test]
async fn double_escape_cancels_the_delayed_restore_and_leaves_no_active_grant() {
    use mika_core::{work_order::WorkOrders, EventBus};
    for stop in [true, false] {
        let orders = WorkOrders::new(EventBus::new(32));
        let request = orders.queue_local();
        let mixer = Arc::new(Mixer::new());
        let (opened, ready) = tokio::sync::oneshot::channel();
        let (leave, closed) = tokio::sync::oneshot::channel();
        let audio = mixer.clone();
        let task = tokio::spawn(async move {
            request
                .run("Music volume", async move {
                    let before = audio.channels.lock()[0].clone();
                    let receipt = lower_for_call(&*audio, &before, 20)?;
                    opened.send(()).unwrap();
                    restore_when_released(audio, receipt, closed, |_| true).await
                })
                .await
        });
        ready.await.unwrap();
        assert_eq!(mixer.channels.lock()[0].gain, 0.2);
        assert_eq!(orders.active().len(), 1);
        if stop {
            orders.stop_control();
        }
        let _ = leave.send(());
        assert_eq!(task.await.unwrap(), (!stop).then_some(Ok(true)));
        assert_eq!(
            mixer.channels.lock()[0].gain,
            if stop { 0.2 } else { 0.8231 }
        );
        assert!(orders.active().is_empty());
    }
}
