//! Local preview of a personal Telegram voice note. A preview cannot be
//! turned into a delivery. Every send requires a new original owner order.
use mika_core::dispatch_once::{Intent, INTRO};
use mika_core::llm::TextToSpeech;
use mika_core::sound::{ogg_opus_length, SoundConverter};
use parking_lot::{Mutex, RwLock};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

const INTRO_OGG: &[u8] = include_bytes!("../assets/mika-intro.ogg");
const MAX_BYTES: usize = 4 * 1024 * 1024;
const LIFETIME: Duration = Duration::from_secs(600);

#[derive(Clone)]
pub struct VoiceClip {
    pub(crate) audio: Arc<[u8]>,
    pub(crate) millis: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteError {
    Voice,
    Conversion,
    Format,
    Stopped,
}

impl VoiceClip {
    /// The duration helper deliberately accepts partial streams for playback.
    /// Delivery additionally needs complete pages, one serial and one channel.
    fn checked(bytes: &[u8]) -> Result<Self, NoteError> {
        let valid = || -> Option<Self> {
            if bytes.len() > MAX_BYTES
                || bytes.get(28..36)? != b"OpusHead"
                || bytes.get(37) != Some(&1)
            {
                return None;
            }
            let millis = u32::try_from(ogg_opus_length(bytes)?.as_millis()).ok()?;
            if !(100..=120000).contains(&millis) {
                return None;
            }
            let serial = bytes.get(14..18)?;
            let mut at = 0usize;
            let mut page = 0u32;
            let mut closed = false;
            while at < bytes.len() {
                let header = bytes.get(at..at + 27)?;
                if closed
                    || !header.starts_with(b"OggS\0")
                    || &header[14..18] != serial
                    || header[18..22] != page.to_le_bytes()
                    || (header[5] & 2 != 0) != (page == 0)
                {
                    return None;
                }
                let data = at + 27 + usize::from(header[26]);
                let sizes = bytes.get(at + 27..data)?;
                let end = data + sizes.iter().map(|v| usize::from(*v)).sum::<usize>();
                // Ogg's non-reflected CRC, with the stored checksum zeroed.
                let mut crc = 0u32;
                for (i, b) in bytes.get(at..end)?.iter().enumerate() {
                    if !(22..26).contains(&i) {
                        crc ^= u32::from(*b) << 24;
                    }
                    for _ in 0..8 {
                        crc = (crc << 1) ^ if crc >> 31 == 1 { 0x04c11db7 } else { 0 };
                    }
                }
                if header[22..26] != crc.to_le_bytes() {
                    return None;
                }
                closed = header[5] & 4 != 0;
                page += 1;
                at = end;
            }
            (closed && page >= 3).then(|| Self {
                audio: Arc::from(bytes),
                millis,
            })
        };
        valid().ok_or(NoteError::Format)
    }
}

/// Not serializable or Debug. Only the main window can request a preview.
#[derive(Clone)]
pub struct NoteDraft {
    pub id: u64,
    /// Remains fixed when a retake produces a new clip id.
    pub origin: u64,
    pub recipient: String,
    pub account: String,
    pub text: String,
    pub millis: u32,
    pub audio: Arc<[u8]>,
    created: Instant,
    until: CancellationToken,
}

#[derive(Default)]
struct Local {
    serial: u64,
    draft: Option<NoteDraft>,
}

struct Synth {
    voice: Arc<dyn TextToSpeech>,
    converter: Arc<dyn SoundConverter>,
}

#[derive(Clone, Default)]
pub struct Notes {
    pub personal: crate::personal_telegram::Personal,
    local: Arc<Mutex<Local>>,
    changed: Arc<tokio::sync::Notify>,
    synth: Arc<RwLock<Option<Arc<Synth>>>>,
}

impl Notes {
    pub fn configure_voice(
        &self,
        voice: Arc<dyn TextToSpeech>,
        converter: Arc<dyn SoundConverter>,
    ) {
        *self.synth.write() = Some(Arc::new(Synth { voice, converter }));
    }
    pub async fn changed(&self) {
        self.changed.notified().await;
    }
    pub fn preview(&self) -> Option<NoteDraft> {
        let mut local = self.local.lock();
        if local
            .draft
            .as_ref()
            .is_some_and(|d| d.until.is_cancelled() || d.created.elapsed() >= LIFETIME)
        {
            local.draft = None;
        }
        local.draft.clone()
    }

    pub fn discard(&self, id: u64) -> bool {
        let mut local = self.local.lock();
        if local.draft.as_ref().is_some_and(|d| d.id == id) {
            if let Some(draft) = local.draft.take() {
                draft.until.cancel();
            }
            self.changed.notify_one();
            return true;
        }
        false
    }

    pub fn clear(&self) {
        let mut local = self.local.lock();
        local.serial = local.serial.wrapping_add(1);
        if let Some(draft) = local.draft.take() {
            draft.until.cancel();
        }
        self.changed.notify_one();
    }

    pub(crate) fn start(&self) -> u64 {
        let mut local = self.local.lock();
        local.serial = local.serial.wrapping_add(1);
        local.serial
    }

    pub(crate) async fn prepare(
        &self,
        intent: &Intent,
        cancel: &CancellationToken,
    ) -> Result<VoiceClip, NoteError> {
        self.render(intent.phrase(), cancel).await
    }

    /// Re-record the local text only. No window grants, delivery capability
    /// or extension of the original ten-minute lifetime are retained here.
    pub async fn retake(&self, id: u64, phrase: &str) -> Result<(), NoteError> {
        let phrase = phrase.trim();
        if phrase.is_empty() || phrase.chars().count() > 640 || phrase.chars().any(char::is_control)
        {
            return Err(NoteError::Format);
        }
        let original = self
            .preview()
            .filter(|d| d.id == id)
            .ok_or(NoteError::Stopped)?;
        let clip = self.render(phrase, &original.until).await?;
        let mut local = self.local.lock();
        if original.until.is_cancelled()
            || original.created.elapsed() >= LIFETIME
            || local.serial != id
            || local.draft.as_ref().is_none_or(|d| d.id != id)
        {
            return Err(NoteError::Stopped);
        }
        local.serial = local.serial.wrapping_add(1);
        local.draft = Some(NoteDraft {
            id: local.serial,
            text: phrase.into(),
            millis: clip.millis,
            audio: clip.audio,
            ..original
        });
        self.changed.notify_one();
        Ok(())
    }
    async fn render(
        &self,
        phrase: &str,
        cancel: &CancellationToken,
    ) -> Result<VoiceClip, NoteError> {
        let synth = self.synth.read().clone();
        tokio::select! {
            biased;
            _=cancel.cancelled()=>Err(NoteError::Stopped),
            clip=async move {
                if phrase.trim_end_matches(['.','!']).to_lowercase()==INTRO.to_lowercase() {
                    return VoiceClip::checked(INTRO_OGG);
                }
                let synth=synth.ok_or(NoteError::Voice)?;
                if !synth.converter.ready(){return Err(NoteError::Conversion)}
                let audio=synth.voice.synthesize(phrase).await.map_err(|_|NoteError::Voice)?;
                let ogg=synth.converter.to_ogg_opus(&audio).await.map_err(|_|NoteError::Conversion)?;
                VoiceClip::checked(&ogg)
            }=>clip
        }
    }

    pub(crate) fn keep(
        &self,
        id: u64,
        intent: &Intent,
        clip: VoiceClip,
        recipient: &str,
        account: &str,
        until: CancellationToken,
    ) -> bool {
        let mut local = self.local.lock();
        if local.serial != id || until.is_cancelled() {
            return false;
        }
        if let Some(draft) = local.draft.take() {
            draft.until.cancel();
        }
        let created = Instant::now();
        local.draft = Some(NoteDraft {
            until: until.clone(),
            id,
            origin: id,
            recipient: recipient.to_string(),
            account: account.to_string(),
            text: intent.phrase().into(),
            millis: clip.millis,
            audio: clip.audio,
            created,
        });
        self.changed.notify_one();
        let changed = self.changed.clone();
        let slot = Arc::downgrade(&self.local);
        tokio::spawn(async move {
            tokio::select! {
                _=tokio::time::sleep(LIFETIME)=>{},
                _=until.cancelled()=>{}
            }
            if let Some(slot) = slot.upgrade() {
                let mut local = slot.lock();
                if local.draft.as_ref().is_some_and(|d| d.created == created) {
                    if let Some(old) = local.draft.take() {
                        old.until.cancel();
                    }
                }
                changed.notify_one();
            }
        });
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn stop_removes_a_preview_even_after_the_order_has_finished() {
        use mika_core::work_order::{Goal, OrderContext, Scope, WorkOrders};
        let orders = WorkOrders::new(mika_core::EventBus::new(10));
        let notes = Notes::default();
        for n in 0..2 {
            let goal=Goal::test_telegram("В Telegram без поиска запиши Алексею Новикову голосовое «Привет, я Мика и меня сильно прокачали»");
            let intent = goal.voice_note().unwrap().clone();
            let id = orders.begin(goal, Scope::default());
            let ctx = OrderContext {
                orders: orders.clone(),
                stamp: orders.stamp(id).unwrap(),
            };
            assert!(ctx.claim_control());
            let clip = notes
                .prepare(&intent, &CancellationToken::new())
                .await
                .unwrap();
            let seq = notes.start();
            assert!(notes.keep(
                seq,
                &intent,
                clip,
                "Алексей",
                "Артём",
                ctx.control_lifetime()
            ));
            assert!(orders.finish(ctx.stamp, mika_core::work_order::Outcome::Completed));
            assert!(notes.preview().is_some());
            if n == 0 {
                assert_eq!(orders.stop_control(), 0);
                assert!(notes.preview().is_none());
            }
        }
        tokio::task::yield_now().await;
        assert!(notes.preview().is_some());
    }
    #[tokio::test]
    async fn retake_needs_the_same_live_draft_and_keeps_the_old_one_on_error() {
        use mika_core::work_order::Goal;
        let notes = Notes::default();
        let goal=Goal::test_telegram("В Telegram без поиска запиши Алексею Новикову голосовое «Привет, я Мика и меня сильно прокачали»");
        let intent = goal.voice_note().unwrap();
        let until = CancellationToken::new();
        let clip = notes.prepare(intent, &until).await.unwrap();
        let first = notes.start();
        assert!(notes.keep(first, intent, clip, "Алексей", "Артём", until.clone()));
        assert_eq!(notes.retake(first, "    ").await, Err(NoteError::Format));
        assert_eq!(
            notes.retake(first, "Тест без синтезатора").await,
            Err(NoteError::Voice)
        );
        let before = notes.preview().unwrap();
        assert_eq!(before.id, first);
        notes.retake(first, &format!("{INTRO}!")).await.unwrap();
        let next = notes.preview().unwrap();
        assert_ne!(next.id, first);
        assert_eq!(next.origin, first);
        assert_eq!(next.created, before.created);
        assert_eq!(next.text, format!("{INTRO}!"));
        assert_eq!(next.account, before.account);
        assert_eq!(notes.retake(first, INTRO).await, Err(NoteError::Stopped));
        until.cancel();
        assert_eq!(notes.retake(next.id, INTRO).await, Err(NoteError::Stopped));
        assert!(notes.preview().is_none());
    }

    #[tokio::test]
    async fn removing_or_replacing_a_draft_cancels_ongoing_synthesis() {
        struct Slow;
        #[async_trait::async_trait]
        impl TextToSpeech for Slow {
            async fn synthesize(&self, _: &str) -> Result<Vec<u8>, String> {
                std::future::pending().await
            }
        }
        #[async_trait::async_trait]
        impl SoundConverter for Slow {
            fn ready(&self) -> bool {
                true
            }
            async fn to_ogg_opus(&self, _: &[u8]) -> Result<Vec<u8>, String> {
                panic!("no audio before cancellation")
            }
            async fn to_wav16k(&self, _: &[u8]) -> Result<Vec<u8>, String> {
                unreachable!()
            }
        }
        let notes = Notes::default();
        notes.configure_voice(Arc::new(Slow), Arc::new(Slow));
        let goal=mika_core::work_order::Goal::test_telegram("В Telegram без поиска запиши Алексею Новикову голосовое «Привет, я Мика и меня сильно прокачали»");
        let intent = goal.voice_note().unwrap();
        for remove in [true, false] {
            let until = CancellationToken::new();
            let clip = notes.prepare(intent, &until).await.unwrap();
            let id = notes.start();
            assert!(notes.keep(id, intent, clip.clone(), "Алексей", "Артём", until));
            let mut render = Box::pin(notes.retake(id, "Не завершится"));
            assert!(futures::poll!(&mut render).is_pending());
            if remove {
                assert!(notes.discard(id));
            } else {
                let next = notes.start();
                assert!(notes.keep(
                    next,
                    intent,
                    clip,
                    "Другой",
                    "Второй",
                    CancellationToken::new()
                ));
            }
            assert_eq!(
                tokio::time::timeout(Duration::from_secs(1), render)
                    .await
                    .unwrap(),
                Err(NoteError::Stopped)
            );
            assert_eq!(notes.preview().is_some(), !remove);
        }
    }

    #[test]
    fn note_rejects_truncated_stereo_corrupt_and_concatenated_recordings() {
        let original = INTRO_OGG;
        assert_eq!(VoiceClip::checked(original).unwrap().millis, 4200);
        for index in [0, 14, 37, original.len() - 2] {
            let mut altered = original.to_vec();
            altered[index] ^= 3;
            assert!(VoiceClip::checked(&altered).is_err());
        }
        assert!(VoiceClip::checked(&original[..original.len() - 1]).is_err());
        assert!(VoiceClip::checked(&[original, original].concat()).is_err());
    }
}
