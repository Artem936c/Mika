//! Data folders. A prerelease has its own profile. It never reads the
//! installed release's override, registry entry, keys or model cache.

use std::ffi::OsString;
use std::path::PathBuf;

pub const DEVELOPMENT: bool = !env!("CARGO_PKG_VERSION_PRE").is_empty();
pub const PROFILE_NAME: &str = if DEVELOPMENT { "Mika Dev" } else { "Mika" };
pub const DATA_OVERRIDE: &str = if DEVELOPMENT {
    "MIKA_DEV_DATA_DIR"
} else {
    "MIKA_DATA_DIR"
};

pub fn data_dir_from(override_dir: Option<OsString>, appdata: Option<OsString>) -> PathBuf {
    if let Some(dir) = override_dir.filter(|d| !d.is_empty()) {
        return PathBuf::from(dir);
    }
    match appdata.filter(|d| !d.is_empty()) {
        Some(dir) => PathBuf::from(dir).join(PROFILE_NAME),
        None => PathBuf::from(PROFILE_NAME),
    }
}

/// `%APPDATA%\Mika`, or the profile override when set.
pub fn data_dir() -> PathBuf {
    data_dir_from(std::env::var_os(DATA_OVERRIDE), std::env::var_os("APPDATA"))
}

pub fn config_path() -> PathBuf {
    data_dir().join("config.toml")
}

/// `%LOCALAPPDATA%\Mika\logs`, or `logs` inside the profile override when set.
pub fn logs_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os(DATA_OVERRIDE).filter(|d| !d.is_empty()) {
        return PathBuf::from(dir).join("logs");
    }
    match std::env::var_os("LOCALAPPDATA").filter(|d| !d.is_empty()) {
        Some(dir) => PathBuf::from(dir).join(PROFILE_NAME).join("logs"),
        None => data_dir().join("logs"),
    }
}

/// Sound of phrases already synthesized: `%LOCALAPPDATA%\Mika\speech-cache`,
/// or inside the profile override when set. Machine-local, like the logs.
pub fn speech_cache_dir() -> PathBuf {
    match logs_dir().parent() {
        Some(parent) => parent.join("speech-cache"),
        None => data_dir().join("speech-cache"),
    }
}

/// Vosk for the wake phrase: `lib` with the library, `model` with the model.
/// Machine-local, next to the logs.
pub fn vosk_dir() -> PathBuf {
    match logs_dir().parent() {
        Some(parent) => parent.join("vosk"),
        None => data_dir().join("vosk"),
    }
}

/// sherpa-onnx for the wake phrase (decision 0048): `lib` with the
/// libraries, `model` with the model. Machine-local, next to the logs.
pub fn sherpa_dir() -> PathBuf {
    match logs_dir().parent() {
        Some(parent) => parent.join("sherpa"),
        None => data_dir().join("sherpa"),
    }
}

/// FFmpeg that Mika downloaded with the user's consent: `ffmpeg.exe`,
/// `ffprobe.exe` and `LICENSE.txt`, flat. Machine-local, next to the logs.
pub fn ffmpeg_dir() -> PathBuf {
    match logs_dir().parent() {
        Some(parent) => parent.join("ffmpeg"),
        None => data_dir().join("ffmpeg"),
    }
}

/// Avatar models the user brought in, a folder per model:
/// `%LOCALAPPDATA%\Mika\models`. Big and machine-local, next to the logs.
pub fn models_dir() -> PathBuf {
    match logs_dir().parent() {
        Some(parent) => parent.join("models"),
        None => data_dir().join("models"),
    }
}

/// Avatar animations the user brought in, a folder per animation:
/// `%LOCALAPPDATA%\Mika\motions` (decision 0040).
pub fn motions_dir() -> PathBuf {
    match logs_dir().parent() {
        Some(parent) => parent.join("motions"),
        None => data_dir().join("motions"),
    }
}

pub fn database_path() -> PathBuf {
    data_dir().join("mika.db")
}

/// Files attached to chat messages, a folder per conversation:
/// `%APPDATA%\Mika\attachments` (decision 0053). Next to `mika.db`, so the
/// database finds it from its own path.
pub fn attachments_dir() -> PathBuf {
    data_dir().join(crate::attach::FOLDER)
}

/// Copies of the data made before a restore: `%APPDATA%\Mika\backups`.
pub fn backups_dir() -> PathBuf {
    data_dir().join("backups")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn development_profile_is_disjoint_from_installed_mika() {
        assert_eq!(DATA_OVERRIDE, "MIKA_DEV_DATA_DIR");
        let roaming = data_dir_from(None, Some("profile".into()));
        assert_eq!(roaming, PathBuf::from("profile").join("Mika Dev"));
        assert_eq!(crate::secrets::SERVICE, "Mika Dev");
        let update = crate::config::UpdatesConfig::default();
        assert!(!update.check_at_start);
        assert_eq!(update.effective_manifest_url(), "");
    }

    #[test]
    fn data_dir_prefers_override() {
        assert_eq!(
            data_dir_from(Some("D:\\x".into()), Some("C:\\A".into())),
            PathBuf::from("D:\\x")
        );
    }

    #[test]
    fn data_dir_uses_appdata_mika() {
        assert_eq!(
            data_dir_from(None, Some("C:\\A".into())),
            PathBuf::from("C:\\A").join(PROFILE_NAME)
        );
    }

    #[test]
    fn models_dir_sits_next_to_the_logs() {
        let models = models_dir();
        assert_eq!(models.file_name().unwrap(), "models");
        assert_eq!(models.parent(), logs_dir().parent());
    }

    #[test]
    fn data_dir_falls_back_to_relative_mika() {
        assert_eq!(data_dir_from(None, None), PathBuf::from(PROFILE_NAME));
    }
}
