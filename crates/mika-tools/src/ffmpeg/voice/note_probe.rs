//! Offline P11 probe for the exact R04 sample using the production encoder arguments.
//! No microphone, bot, Telegram client, account details or network input.
use super::{ogg_opus_args, SoundKind};
use mika_core::sound::ogg_opus_length;
use std::path::{Path, PathBuf};
use std::process::Command;

fn ffmpeg(binary: &Path, args: &[String]) -> Vec<u8> {
    let output = Command::new(binary).args(args).output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

/// Compare the energy in 20 ms windows, independent of codec phase and gain.
fn envelope(binary: &Path, file: &Path, format: &str) -> Vec<f64> {
    let file = format!("file:{}", file.display());
    let args = [
        "-nostdin",
        "-v",
        "error",
        "-format_whitelist",
        format,
        "-protocol_whitelist",
        "file",
        "-i",
        &file,
        "-ar",
        "48000",
        "-ac",
        "1",
        "-f",
        "s16le",
        "pipe:1",
    ];
    let bytes = ffmpeg(binary, &args.map(String::from));
    bytes
        .as_chunks::<1920>()
        .0
        .iter()
        .map(|window| {
            window
                .as_chunks::<2>()
                .0
                .iter()
                .map(|v| f64::from(i16::from_le_bytes(*v)).powi(2))
                .sum::<f64>()
                .sqrt()
        })
        .collect()
}

#[test]
#[ignore = "offline voice probe, requires MIKA_TEST_FFMPEG with libopus"]
fn mika_voice_note_round_trip_keeps_speech_without_origin_tags() {
    let binary =
        PathBuf::from(std::env::var_os("MIKA_TEST_FFMPEG").expect("absolute path to FFmpeg"));
    assert!(binary.is_absolute() && binary.is_file());
    let work = tempfile::tempdir().unwrap();
    let original = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("frontend/src/assets/voice/mika-intro.mp3");
    let tagged = work.path().join("tagged.mp3");
    let dest = work.path().join("note.ogg");
    let input = format!("file:{}", original.display());
    let output = format!("file:{}", tagged.display());
    let tag_args = [
        "-nostdin",
        "-v",
        "error",
        "-n",
        "-format_whitelist",
        "mp3",
        "-protocol_whitelist",
        "file",
        "-i",
        &input,
        "-c:a",
        "copy",
        "-metadata",
        "title=PRIVATE_TAG_TITLE",
        "-metadata",
        "artist=PRIVATE_TAG_AUTHOR",
        "-metadata",
        "comment=PRIVATE_TAG_COMMENT",
        &output,
    ];
    ffmpeg(&binary, &tag_args.map(String::from));
    let marker = b"PRIVATE_TAG_";
    let tagged_bytes = std::fs::read(&tagged).unwrap();
    assert!(tagged_bytes.windows(marker.len()).any(|s| s == marker));

    ffmpeg(&binary, &ogg_opus_args(&tagged, "mp3", &dest));
    let bytes = std::fs::read(&dest).unwrap();
    assert_eq!(SoundKind::of(&bytes), SoundKind::OggOpus);
    assert!(
        bytes.windows(10).any(|s| s == b"OpusHead\x01\x01"),
        "mono Opus"
    );
    assert!(
        !bytes.windows(marker.len()).any(|s| s == marker),
        "input tags reached the voice note"
    );
    let duration = ogg_opus_length(&bytes).unwrap().as_millis();
    assert!((4100..=4300).contains(&duration), "{duration} ms");
    let a = envelope(&binary, &original, "mp3");
    let b = envelope(&binary, &dest, "ogg");
    assert!(a.len() >= 205 && a.len().abs_diff(b.len()) <= 1);
    let dot = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
    let similarity = dot(&a, &b) / (dot(&a, &a) * dot(&b, &b)).sqrt();
    assert!(similarity > 0.95, "envelopes differ ({similarity})");
    eprintln!(
        "mono Opus, {duration} ms, {} bytes, 20 ms energy similarity {similarity:.4}",
        bytes.len()
    );
    work.close().unwrap();
    assert!(!tagged.exists() && !dest.exists());
}
