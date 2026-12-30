"""Run local speech fixtures using an explicitly trusted TinyASR CLI.

The JSON output is private test data. This script never sends or executes
a spoken instruction. Output paths must be new.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import subprocess

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("fixtures",type=Path)
    parser.add_argument("executable",type=Path)
    parser.add_argument("digest")
    parser.add_argument("transcripts",type=Path)
    parser.add_argument("--scroll", action="store_true", help="Use the ten scroll control samples")
    args = parser.parse_args()
    exe=args.executable.resolve(strict=True)
    if not exe.is_file() or sha256(exe.read_bytes()).hexdigest()!=args.digest.lower():
        parser.error("CLI digest does not match")
    if args.transcripts.exists():
        parser.error("Choose a new output file")
    rows=[]
    for profile in ("s1-n0","s0.92-n0","s1.12-n0","s1-n20"):
        for n in range(1, 11 if args.scroll else 10):
            sample=args.fixtures / f"{profile}-{n}.wav"
            if not sample.is_file() or sample.stat().st_size>1_600_100:
                parser.error(f"Invalid file {sample.name}")
            result=subprocess.run([str(exe),"ru"],input=sample.read_bytes(),capture_output=True,
                                  timeout=40,check=True,cwd=exe.parent,env={})
            rows.append({"name":sample.stem,"code":result.returncode,"text":result.stdout.decode().strip()})
    with args.transcripts.open("x",encoding="utf-8") as target:
        json.dump(rows,target,ensure_ascii=False)
    print(f"Transcribed {len(rows)} local samples")

if __name__=="__main__":
    main()
