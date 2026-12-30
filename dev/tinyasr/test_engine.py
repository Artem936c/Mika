"""Offline test of a standalone recognizer with no accounts or microphone."""
import io
import os
import re
import subprocess
import sys
import time
import wave
from pathlib import Path


def wav(pcm):
    out = io.BytesIO()
    with wave.open(out, 'wb') as out_wav:
        out_wav.setparams((1, 2, 16000, 0, 'NONE', ''))
        out_wav.writeframes(pcm)
    return out.getvalue()


def exercise(exe, sample):
    def invoke(data, lang='ru', valid=True):
        before = time.perf_counter()
        run = subprocess.run([str(exe), lang], cwd=exe.parent, input=data,
                             capture_output=True, timeout=45)
        answer = run.stdout.decode("utf-8").strip()
        assert (run.returncode == 0) == valid, (lang, run.returncode, run.stderr[:150])
        if not valid:
            assert not answer, answer
        return answer, round(1000 * (time.perf_counter() - before))

    for bad in [b'', b'RIFF', b'not a sound', wav(bytes(16000))[:-1], wav(b'\x01')]:
        invoke(bad, valid=False)
    invoke(wav(bytes(32000)), lang='not-a-language', valid=False)
    assert not invoke(wav(bytes(32000)))[0]
    correct = "привет я мика и меня сильно прокачали".split()
    for speed in [1, 0.9, 1.1]:
        pcm = subprocess.check_output([os.environ.get('FFMPEG', 'ffmpeg'),'-v','error','-i',str(sample),'-af',f'atempo={speed}',
                                     '-ac','1','-ar','16000','-f','s16le','-'])
        text, ms = invoke(wav(pcm))
        print(f"{speed}x · {ms} ms · {text}")
        assert re.findall(r'[а-яё]+', text.lower()) == correct, text
    print('PASS — malformed inputs, silence, Russian words and timing')


if __name__ == '__main__':
    exercise(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve())
