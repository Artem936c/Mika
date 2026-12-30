# SPDX-License-Identifier: GPL-3.0-or-later
"""Offline build of the separate command-line recognizer, with its sources."""
import argparse
import gzip
import hashlib
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
REVISION = "8bdecc4d2bdd3eb53f3c7961372f8b102ea86dd0"
TREE = "dc5fcadef5319c3a76a211f4e8309290daf6120b8387436be019db962399bcd9"
MODELS = {
    "en-ru-uk.tzf": ("5215d4e6c90b9c119f1267862d83833ba5b6ea9c28c5df4ebefe4265e26f2f53",
                     "78ab8bfdf294829dcc804ec9403283bb9ce4e69483ea59812c49ea5934b7ee69"),
    "silero_vad.onnx": ("4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13",
                        "f6f4407b41e05e277e7f5cfd9b9ae957b1dfe763c6076a934734c0b448e09b31"),
}


def sha(data):
    return hashlib.sha256(data).hexdigest()


def sources(upstream):
    files = [*upstream.joinpath("src").rglob("*"),
             *(upstream / n for n in ("Cargo.toml", "LICENSE", "LICENSE-EXCEPTION.md", "README.md"))]
    data = {f.relative_to(upstream).as_posix(): f.read_bytes() for f in files if f.is_file()}
    h = hashlib.sha256()
    for name, contents in sorted(data.items(), key=lambda v: Path(v[0]).parts):
        h.update(name.encode() + b"\0" + hashlib.sha256(contents).digest())
    if h.hexdigest() != TREE:
        raise ValueError(f"Expected unmodified sources from {REVISION} (LF line endings)")
    return data


def build(upstream, out, target):
    data = sources(upstream)
    if out.exists():
        raise ValueError("Choose a new output folder")
    out.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=out.parent) as temp:
        work = Path(temp)
        root = work / "package"
        src = root / "source"
        for name, contents in data.items():
            dest = src / "upstream" / name
            dest.parent.mkdir(exist_ok=True, parents=True)
            dest.write_bytes(contents)
        for name in ["main.rs", "build.py", "test_engine.py", "README.md"]:
            shutil.copyfile(HERE / name, src / name)
        for name in ["LICENSE", "LICENSE-EXCEPTION.md"]:
            (root / name).write_bytes(data[name])
        for name, (compressed, plain) in MODELS.items():
            archive = upstream / "models" / (name + ".gz")
            if archive.exists():
                buf = archive.read_bytes()
                if sha(buf) != compressed:
                    raise ValueError(f"Unexpected model archive {name}")
                raw = gzip.decompress(buf)
            else:
                # The source package already includes the uncompressed originals.
                raw = (upstream.parent.parent / name).read_bytes()
            if sha(raw) != plain:
                raise ValueError(f"Unexpected model contents {name}")
            (root / name).write_bytes(raw)

        windows = ("windows" in target) if target else sys.platform == "win32"
        exe = root / ("tinyasr.exe" if windows else "tinyasr")
        rust = ["rustc", "-O", "--edition=2024", "-C", "panic=abort", "-C", "strip=symbols",
                "--remap-path-prefix", f"{work}=."]
        if target:
            rust += ["--target", target]
        lib = work / "libtinyasr.rlib"
        subprocess.run([*rust, "--crate-type", "rlib", "--crate-name", "tinyasr",
                        "--cfg", 'feature="std"', src / "upstream/src/lib.rs", "-o", lib], check=True)
        subprocess.run([*rust, "-D", "warnings", "--extern", f"tinyasr={lib}", src / "main.rs",
                        "-o", work / exe.name], check=True)
        shutil.move(work / exe.name, exe)
        digest = sha(exe.read_bytes())
        (root / "SHA256SUMS.txt").write_text(
            "".join(f"{sha(p.read_bytes())}  {p.relative_to(root).as_posix()}\n"
                    for p in sorted(root.rglob("*")) if p.is_file()), encoding="utf-8")
        root.rename(out)
    print(f"MIKA_TINYASR_SHA256={digest}")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("upstream", type=Path)
    p.add_argument("output", type=Path)
    p.add_argument("--target")
    options = p.parse_args()
    build(options.upstream.resolve(), options.output.resolve(), options.target)
