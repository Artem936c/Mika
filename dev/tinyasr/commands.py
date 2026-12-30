"""Make the optional TinyASR command fixtures from seven local WAVs.

Use dry, trimmed clips 1.wav .. 7.wav as listed in dev/RECOGNITION.md.
With --desk use 1.wav .. 9.wav for inbox and player checks instead.
With --scroll use 1.wav .. 10.wav for the local scroll controls.
Never writes to the input files. No network or microphone access.
"""
import argparse
import array
import math
from pathlib import Path
import random
import subprocess
import wave


def samples(path: Path, speed: float, snr: int, rng: random.Random):
    pcm = subprocess.check_output([
        "ffmpeg", "-nostdin", "-v", "error", "-i", str(path), "-t", "50",
        "-af", f"atempo={speed}", "-ac", "1", "-ar", "16000", "-f", "s16le", "-",
    ])
    if not snr:
        return pcm
    signal = array.array("h", pcm)
    if not signal:
        raise ValueError(f"Empty input {path.name}")
    sigma = math.sqrt(sum(s*s for s in signal)/len(signal)) / (10**(snr/20))
    return array.array("h", (
        max(-32768, min(32767, round(x+rng.gauss(0, sigma)))) for x in signal
    )).tobytes()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("out", type=Path)
    kind = parser.add_mutually_exclusive_group()
    kind.add_argument("--scroll", action="store_true", help="Ten scroll phrases, including three refusals")
    kind.add_argument("--desk",action="store_true",help="Nine desktop and voice control phrases")
    args = parser.parse_args()
    count = 10 if args.scroll else 9 if args.desk else 7
    sources = [args.source / f"{i}.wav" for i in range(1, count + 1)]
    for path in sources:
        if not path.is_file():
            parser.error(f"Missing input {path.name}")
    args.out.mkdir(parents=True, exist_ok=False)
    for speed, snr in [(1, 0), (0.92, 0), (1.12, 0), (1, 20)]:
        rng = random.Random(159)
        for i, path in enumerate(sources, 1):
            data = samples(path, speed, snr, rng)
            target = args.out / f"s{speed}-n{snr}-{i}.wav"
            with wave.open(str(target), "wb") as out:
                out.setparams((1, 2, 16000, 0, "NONE", ""))
                out.writeframes(data)


if __name__ == "__main__":
    main()
