// SPDX-License-Identifier: GPL-3.0-or-later
//! Standalone transcriber. Supply one mono PCM16 16 kHz WAV on standard
//! input and receive a UTF-8 transcript on standard output.
use std::{
    env,
    io::{self, Read},
    process::ExitCode,
};
use tinyasr::{Models, Transcription};

const LIMIT: usize = 44 + 50 * 16_000 * 2;

fn decode(data: &[u8]) -> Result<Vec<f32>, &'static str> {
    if data.len() <= 44
        || data.len() > LIMIT
        || !data.len().is_multiple_of(2)
        || &data[0..4] != b"RIFF"
        || data[4..8] != ((data.len() - 8) as u32).to_le_bytes()
        || &data[8..16] != b"WAVEfmt "
        || data[16..20] != 16u32.to_le_bytes()
        || data[20..24] != [1, 0, 1, 0]
        || data[24..28] != 16_000u32.to_le_bytes()
        || data[28..32] != 32_000u32.to_le_bytes()
        || data[32..36] != [2, 0, 16, 0]
        || &data[36..40] != b"data"
        || data[40..44] != ((data.len() - 44) as u32).to_le_bytes()
    {
        return Err("Expected 16 kHz mono PCM16 WAV, 50 s maximum.");
    }
    Ok(data[44..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|s| i16::from_le_bytes(*s) as f32 / 32768.)
        .collect())
}

fn run() -> Result<(), &'static str> {
    let lang = env::args().nth(1).ok_or("Specify ru, uk or en.")?;
    if !matches!(lang.as_str(), "ru" | "en" | "uk") || env::args().count() != 2 {
        return Err("Unsupported arguments.");
    }
    let mut data = Vec::new();
    io::stdin()
        .lock()
        .take((LIMIT + 1) as u64)
        .read_to_end(&mut data)
        .map_err(|_| "Cannot read stdin.")?;
    let pcm = decode(&data)?;
    let path = env::current_exe().map_err(|_| "Missing program folder.")?;
    let folder = path.parent().ok_or("Missing model folder.")?;
    let mut models =
        Models::load_file(folder.join("en-ru-uk.tzf"), folder.join("silero_vad.onnx"))?;
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(4));
    models.set_threads(threads);
    let mut words = Transcription::new(&models, &lang, tinyasr::DEFAULT_BEAM)
        .map_err(|_| "Unsupported language.")?;
    words.push(&pcm);
    words.finish();
    let mut result = String::new();
    for word in words.flatten() {
        if !word.join && !result.is_empty() {
            result.push(' ')
        }
        result.push_str(&word.text);
    }
    println!("{}", result.trim());
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
