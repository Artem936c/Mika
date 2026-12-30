//! In-memory local playback only. There is deliberately no send command.
use crate::app::Ctx;
use base64::Engine;
use mika_core::config::{Config, TtsEngine};
use mika_core::llm::TextToSpeech;
use mika_providers::live::Live;
use parking_lot::Mutex;
use std::sync::Arc;
use tauri::Emitter;

struct NoteVoice {
    config: Arc<Mutex<Config>>,
    live: Live,
}

#[async_trait::async_trait]
impl TextToSpeech for NoteVoice {
    async fn synthesize(&self, text: &str) -> Result<Vec<u8>, String> {
        let (provider, voice, rate) = {
            let v = &self.config.lock().voice;
            (v.tts == TtsEngine::Provider, v.voice.clone(), v.rate)
        };
        if provider {
            return self.live.synthesize(text).await;
        }
        let phrase = text.to_string();
        tokio::task::spawn_blocking(move || mika_audio::win::note_wav(&phrase, &voice, rate))
            .await
            .map_err(|_| "Голос Windows недоступен".to_string())?
    }
}

pub fn configure(env: &mika_tools::ToolEnv, config: Arc<Mutex<Config>>, live: Live) {
    let converter =
        mika_tools::ffmpeg::FfmpegSound::new(env.runner.clone(), env.shared.ffmpeg_path.clone());
    env.shared
        .voice_notes
        .configure_voice(Arc::new(NoteVoice { config, live }), Arc::new(converter));
}

pub fn watch(ctx: &Arc<Ctx>) {
    let Some(app) = ctx.app.get().cloned() else {
        return;
    };
    let notes = ctx.tool_env().shared.voice_notes.clone();
    tauri::async_runtime::spawn(async move {
        let mut prior = None;
        loop {
            notes.changed().await;
            let next = notes.preview().map(|d| d.id);
            if prior == next {
                continue;
            }
            prior = next;
            let _ = app.emit_to(
                "island",
                crate::tray::UI_CHANNEL,
                serde_json::json!({"action":"voice_note","available":next.is_some()}),
            );
        }
    });
}

#[derive(serde::Serialize)]
pub struct Preview {
    id: u64,
    recipient: String,
    account: String,
    text: String,
    millis: u32,
    opus: String,
}

#[tauri::command]
pub fn voice_note_preview(
    window: tauri::WebviewWindow,
    ctx: tauri::State<'_, Arc<Ctx>>,
    origin: Option<String>,
) -> Option<Preview> {
    if window.label() != "island" || ctx.config.lock().voice.on_call {
        return None;
    }
    let note = ctx.tool_env().shared.voice_notes.preview()?;
    if origin.is_some_and(|id| id != note.origin.to_string()) {
        return None;
    }
    Some(Preview {
        id: note.id,
        recipient: note.recipient,
        account: note.account,
        text: note.text,
        millis: note.millis,
        opus: base64::engine::general_purpose::STANDARD.encode(note.audio),
    })
}

#[tauri::command]
pub fn voice_note_discard(
    window: tauri::WebviewWindow,
    ctx: tauri::State<'_, Arc<Ctx>>,
    id: u64,
) -> bool {
    window.label() == "island" && ctx.tool_env().shared.voice_notes.discard(id)
}

#[tauri::command]
pub async fn voice_note_retake(
    window: tauri::WebviewWindow,
    ctx: tauri::State<'_, Arc<Ctx>>,
    id: u64,
    text: String,
) -> Result<bool, String> {
    if window.label() != "island" || ctx.config.lock().voice.on_call {
        return Ok(false);
    }
    Ok(ctx
        .tool_env()
        .shared
        .voice_notes
        .retake(id, &text)
        .await
        .is_ok())
}
