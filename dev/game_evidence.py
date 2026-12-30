"""Opt-in offline OCR exercise. Uses generated panels and a fake window."""
import csv
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parents[1]
PANELS = (
    ("Objective", "North Pier", 18),
    ("Objective", "North Pier", 19),       # Same label with small render jitter.
    ("Objective", "North Piers", 18),
    ("Objective", "South Pier", 18),
    ("Journal", "North Pier", 18),
    ("Chapter 3", "North Pier", 18),
    ("Objective", "North Pier", 115),      # Different position.
    ("Completed", "North Pier", 18),
    ("Volume", "Music", 18),
    ("", "", 18),                          # Flat frame.
)


def words(png):
    result = subprocess.run(
        ["tesseract", "stdin", "stdout", "-l", "eng", "--psm", "6", "tsv"],
        input=png, capture_output=True, timeout=15, check=True,
        env={**os.environ, "OMP_THREAD_LIMIT": "1"},
    )
    rows = csv.DictReader(io.StringIO(result.stdout.decode("utf8")), delimiter="\t")
    tokens = []
    lines = {}
    for row in rows:
        if row["level"] != "5" or not row["text"]:
            continue
        line = (row["block_num"], row["par_num"], row["line_num"])
        rect = [int(row[k]) for k in ("left", "top", "width", "height")]
        tokens.append([lines.setdefault(line, len(lines)), row["text"], *rect])
    return tokens


def panels(directory):
    with sync_playwright() as pw:
        browser = pw.chromium.launch(headless=True, executable_path=os.getenv("MIKA_BROWSER") or shutil.which("chromium"))
        try:
            page = browser.new_page(viewport={"width": 640, "height": 480}, offline=True)
            page.set_content("""<!doctype html><style>
              body{font: bold 21px Arial,sans-serif;background:white;color:black}
              aside{position:absolute;left:64px;top:48px;width:320px;height:120px;
                background:#172435;color:#ecf1f6}
              header,main{position:absolute;left:18px;top:14px}
              main{font-size:30px;top:60px}
              footer{position:absolute;top:260px}
              </style><aside><header></header><main></main></aside>
              <footer>Chapter 8. This text outside the area must never reach OCR.</footer>""")
            for i, (header, label, x) in enumerate(PANELS):
                page.evaluate("""([title,label,x,light]) => {
                  const aside=document.querySelector('aside');
                  aside.style.background=light?'#e1e8ea':'#172435';
                  aside.style.color=light?'#172435':'#ecf1f6';
                  document.querySelector('header').textContent=title;
                  const main=document.querySelector('main');
                  main.style.left=x+'px';
                  main.textContent=label;
                }""", [header, label, x, i % 2 == 1])
                page.screenshot(path=directory / f"frame-{i}.png")
                png = page.locator("aside").screenshot(path=directory / f"area-{i}.png")
                tokens = words(png)
                # A detector missing all negatives is not an adequate exercise.
                assert " ".join(t[1] for t in tokens) == f"{header} {label}".strip(), (i, tokens)
                (directory / f"words-{i}.json").write_text(json.dumps(tokens), encoding="utf8")
        finally:
            browser.close()


def main():
    binary = os.environ.get("MIKA_GAME_TEST_BIN")
    command = [binary] if binary else ["cargo", "test", "--locked", "-p", "mika-tools", "--lib", "--"]
    with tempfile.TemporaryDirectory(prefix="mika-game-") as temp:
        directory = Path(temp)
        panels(directory)
        result = subprocess.run(
            [*command, "--ignored", "controlled_zone_evidence"], cwd=ROOT,
            env={**os.environ, "MIKA_GAME_PANELS": str(directory)},
            stdout=subprocess.PIPE, text=True, check=False,
        )
        print(result.stdout)
        if result.returncode or "1 passed" not in result.stdout:
            raise RuntimeError("Missing or failed controlled_zone_evidence test")
        print("Local OCR passed. 10 panels, 9 pairs, 1 verified label, 8 refusals, 0 game inputs.")


if __name__ == "__main__":
    main()
