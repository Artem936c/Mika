//! An optional offline speech recognizer. Only WAV crosses the process boundary.
use crate::{
    config::VoiceConfig,
    conversation::{input, Recognition},
};
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

const ASR: &str = "en-ru-uk.tzf";
const VAD: &str = "silero_vad.onnx";
const ASR_HASH: &str = "78ab8bfdf294829dcc804ec9403283bb9ce4e69483ea59812c49ea5934b7ee69";
const VAD_HASH: &str = "f6f4407b41e05e277e7f5cfd9b9ae957b1dfe763c6076a934734c0b448e09b31";
const BROKEN: &str =
    "Не удалось проверить файлы TinyASR. Восстанови папку tinyasr из комплекта Мики.";
const FAILED: &str = "TinyASR не смогла распознать запись. Звук остался на этом ПК.";
const EXE: &str = if cfg!(windows) {
    "tinyasr.exe"
} else {
    "tinyasr"
};

/// A missing explicitly chosen engine blocks capture. Automatic input can use
/// bundled recognition on a fresh profile without changing existing preferences.
pub fn choose(voice: &VoiceConfig, vosk: bool, tiny: bool) -> Recognition {
    if voice.tiny_asr {
        if tiny {
            Recognition::Tiny
        } else {
            Recognition::Unavailable
        }
    } else if !voice.local_recognition && voice.stt_model.trim().is_empty() && tiny && !vosk {
        Recognition::Tiny
    } else {
        input(
            voice.local_recognition,
            vosk,
            !voice.stt_model.trim().is_empty(),
        )
    }
}

fn language(raw: &str) -> Result<&'static str, String> {
    match raw
        .trim()
        .split(['-', '_'])
        .next()
        .unwrap_or("")
        .to_lowercase()
        .as_str()
    {
        "" | "ru" => Ok("ru"),
        "uk" => Ok("uk"),
        "en" => Ok("en"),
        _ => Err("Для этого пакета TinyASR выбери русский, украинский или английский язык.".into()),
    }
}

fn verify(file: &Path, expected: &str, limit: u64) -> Result<(), String> {
    let meta = file.symlink_metadata().map_err(|_| BROKEN)?;
    if expected.len() != 64 || !meta.is_file() || meta.len() == 0 || meta.len() > limit {
        return Err(BROKEN.into());
    }
    let mut digest = Sha256::new();
    let mut reader = std::fs::File::open(file).map_err(|_| BROKEN)?;
    std::io::copy(&mut reader, &mut digest).map_err(|_| BROKEN)?;
    if format!("{:x}", digest.finalize()) != expected {
        return Err(BROKEN.into());
    }
    Ok(())
}

#[derive(Clone)]
pub struct Engine {
    folder: PathBuf,
    digest: String,
}

impl Engine {
    /// Never resolve a helper through PATH, settings, model output or a dialog.
    /// The package builder pins the particular executable into the application.
    pub fn bundled() -> Option<Self> {
        let digest = option_env!("MIKA_TINYASR_SHA256")?.to_owned();
        let folder = std::env::current_exe().ok()?.parent()?.join("tinyasr");
        Some(Self { folder, digest }).filter(Self::available)
    }

    fn available(&self) -> bool {
        self.digest.len() == 64
            && !self.folder.is_symlink()
            && [EXE, ASR, VAD]
                .iter()
                .all(|name| self.folder.join(name).is_file())
    }

    fn verified(&self) -> Result<PathBuf, String> {
        if !self.available() {
            return Err(BROKEN.into());
        }
        let exe = self.folder.join(EXE);
        verify(&exe, &self.digest, 32 * 1024 * 1024)?;
        verify(&self.folder.join(ASR), ASR_HASH, 38257705)?;
        verify(&self.folder.join(VAD), VAD_HASH, 2204103)?;
        Ok(exe)
    }

    pub async fn transcribe(&self, wav: &[u8], lang: &str) -> Result<String, String> {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let code = language(lang)?;
        if wav.len() <= 44 || wav.len() > 50 * 32000 + 44 {
            return Err(FAILED.into());
        }
        let checked = self.clone();
        let exe = tokio::task::spawn_blocking(move || checked.verified())
            .await
            .map_err(|_| BROKEN)??;
        let mut cmd = tokio::process::Command::new(exe);
        cmd.arg(code)
            .current_dir(&self.folder)
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        #[cfg(windows)]
        {
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
            if let Some(dir) = std::env::var_os("SystemRoot") {
                cmd.env("SystemRoot", dir);
            }
        }
        // A dropped turn kills the worker. Keep both audio and text off disk.
        let worker = async {
            let mut child = cmd.spawn().map_err(|_| FAILED)?;
            let mut stdin = child.stdin.take().ok_or(FAILED)?;
            stdin.write_all(wav).await.map_err(|_| FAILED)?;
            drop(stdin);
            let mut out = Vec::new();
            child
                .stdout
                .take()
                .ok_or(FAILED)?
                .take(32769)
                .read_to_end(&mut out)
                .await
                .map_err(|_| FAILED)?;
            if out.len() > 32768 || !child.wait().await.map_err(|_| FAILED)?.success() {
                return Err(FAILED.to_owned());
            }
            let text = std::str::from_utf8(&out).map_err(|_| FAILED)?.trim();
            if text.chars().any(char::is_control) {
                return Err(FAILED.into());
            }
            Ok(text.to_owned())
        };
        tokio::time::timeout(Duration::from_secs(40), worker)
            .await
            .map_err(|_| FAILED)?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::VoiceConfig;
    use crate::conversation::Recognition;
    #[test]
    fn tinyasr_is_local_or_unavailable_and_never_retries_elsewhere() {
        let mut voice = VoiceConfig {
            local_recognition: true,
            tiny_asr: true,
            stt_model: "configured".into(),
            ..Default::default()
        };
        assert_eq!(choose(&voice, true, true), Recognition::Tiny);
        assert_eq!(choose(&voice, true, false), Recognition::Unavailable);
        voice.local_recognition = false;
        assert_eq!(choose(&voice, true, false), Recognition::Unavailable);
        voice.tiny_asr = false;
        assert_eq!(choose(&voice, true, true), Recognition::Configured);
        voice.stt_model.clear();
        assert_eq!(choose(&voice, false, true), Recognition::Tiny);
        assert_eq!(language("ru-RU"), Ok("ru"));
        assert_eq!(language("UK_ua"), Ok("uk"));
        assert!(language("ru;run").is_err());
    }

    #[test]
    fn corrupted_engine_never_sees_recording() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test");
        std::fs::write(&path, b"one").unwrap();
        let digest = format!("{:x}", Sha256::digest(b"one"));
        assert!(verify(&path, &digest, 3).is_ok());
        assert!(verify(&path, &digest, 2).is_err());
        std::fs::write(&path, b"two").unwrap();
        assert!(verify(&path, &digest, 3).is_err());
        assert!(verify(&path, "", 3).is_err());
        assert!(verify(dir.path(), &digest, 3).is_err());
    }

    /// The caller must supply a built, trusted local recognizer and test WAV.
    /// This runs as part of dev/tinyasr verification, never downloads files.
    #[tokio::test]
    #[ignore = "requires the trusted optional TinyASR binary and two local models"]
    async fn tinyasr_real_round_trip_when_packaged() {
        let folder = std::env::var_os("MIKA_TEST_TINYASR").expect("test kit");
        let path = PathBuf::from(folder);
        let wav = std::fs::read(path.join("intro.wav")).unwrap();
        let engine = Engine {
            folder: path.join("tinyasr"),
            digest: std::env::var("MIKA_TEST_TINY_SHA256").unwrap(),
        };
        assert!(engine.available());
        assert!(engine.transcribe(&wav, "xx").await.is_err());
        let text = engine.transcribe(&wav, "ru").await.unwrap();
        assert_eq!(
            crate::pause::phrase_words(&text)
                .collect::<Vec<_>>()
                .join(" "),
            "привет я мика и меня сильно прокачали"
        );
        assert!(engine.transcribe(&[], "ru").await.is_err());
        // Optional third fixture. Only the command and typed arguments are
        // checked, with no GUI, tools, actions, uploads or account access.
        if let Some(root) = std::env::var_os("MIKA_TEST_COMMANDS") {
            let dir = std::path::PathBuf::from(root);
            for profile in ["s1-n0", "s0.92-n0", "s1.12-n0", "s1-n20"] {
                for i in 1..=7 {
                    let bytes = std::fs::read(dir.join(format!("{profile}-{i}.wav"))).unwrap();
                    let heard = engine.transcribe(&bytes, "ru-RU").await.unwrap();
                    crate::quick::command_from_recording(i, &heard);
                }
            }
        }
    }
}
