"""Check a private project runner export without calling the runner or executing its files."""
import argparse
import hashlib
import json
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[1]
TEMPLATES = ROOT / "crates/mika-tools/src/project_examples/templates"
LANGUAGES = {
    "rust", "python", "javascript", "typescript", "csharp", "c", "cpp",
    "java", "kotlin", "go", "php", "web", "sql", "powershell",
}
BASELINE = json.loads((ROOT / "dev/fixtures/escape.json").read_text(encoding="utf8"))
EXTRA = [
    ("repeat_after_virtual_up", "D41 u43 D61 U450 D480", 480),
    ("release_after_repeat", "D290 D470 U550 D890", 890),
    ("wide_hold", "D4294967285 D4294967301 U4294967700", -1),
    ("wide_outside", "D4294967333 U4294967340 D4294967934", -1),
]
HOLD = "hold_is_not_double"


def reference(events):
    """Record physical down edges. Synthetic events do not change physical state."""
    previous = None
    down = False
    for item in events.split():
        if item.startswith("U"):
            down = False
        elif item.startswith("D") and not down:
            down = True
            ms = int(item[1:])
            if previous is not None and 0 <= ms - previous <= 600:
                return ms
            previous = ms
    return -1


def check_inputs():
    data = [(s["id"], s["events"], s["expected"]) for s in BASELINE] + EXTRA
    assert len(data) == len(set(i for i, _, _ in data)) == 52
    for name, recording, expected in data:
        assert reference(recording) == expected, name
    return data


def check_log(log, exit_code):
    result = log["transcript"]
    assert result["tree_empty"] and result["complete"] and not result["redacted"]
    assert result["end"] == "exited" and result["exit"] == exit_code
    assert log["folder"] and log["program"] and result["elapsed_ms"] >= 0
    assert result["pid"] or log["program"].startswith("SQLite ")


def check_report(report):
    data = check_inputs()
    lang = report["language"]
    assert lang in LANGUAGES and report["verdict"] == "verified", lang
    assert data == [(s["id"], s["events"], s["expected"]) for s in report["samples"]]
    assert report["task_id"] and report["epoch"] and report["job"]
    assert report["probes"] or lang == "sql"
    for log in report["probes"]:
        check_log(log, 0)
    assert [t["phase"] for t in report["tests"]] == ["before", "target", "full", "audit"]
    changed = report["tests"][-1]["version"]
    assert changed != report["version"]
    for digest in (report["run"], report["suite"], changed, report["version"]):
        assert re.fullmatch(r"[0-9a-f]{64}", digest)
    folders = set()
    for test in report["tests"]:
        stage = test["phase"]
        baseline = stage == "before"
        target = stage == "target"
        requested = [data[1]] if target else data[48:] if stage == "audit" else data[:48]
        assert test["version"] == (report["version"] if baseline else changed)
        assert test["suite"] == report["suite"] and test["report_complete"]
        assert test["filtered"] == (47 if target else 0) and test["filter"] == (HOLD if target else None)
        assert test["exit"] == (101 if lang == "rust" and baseline else 0)
        assert test["log"]
        for command in test["log"][:-1]:
            check_log(command, 0)
        final = test["log"][-1]
        check_log(final, test["exit"])
        folders.add(final["folder"])
        records = {c["id"]: c for c in test["cases"]}
        assert len(records) == len(test["cases"]) == len(requested)
        values = []
        for name, _, expected in requested:
            failed = baseline and name == HOLD
            row = records[name]
            assert row["state"] == ("failed" if failed else "passed")
            value = 65 if failed else expected
            values.append(value)
            assert row["actual"] == (None if lang == "rust" and not failed else value)
        stdout = final["transcript"]["stdout"]
        if lang == "rust":
            for name, _, _ in requested:
                state = "FAILED" if name == HOLD and baseline else "ok"
                assert f"test {name} ... {state}" in stdout.splitlines()
        else:
            assert stdout.splitlines() == [f"{i}\t{v}" for i, v in enumerate(values)]
    assert len(folders) == 4
    diff = report["diff"]
    filename = Path(diff["path"]).name
    assert re.fullmatch(r"[A-Za-z]+\.[A-Za-z0-9]+", filename)
    source = TEMPLATES / ("escape.rs.in" if lang == "rust" else filename)
    lines = source.read_text(encoding="utf8").splitlines(keepends=True)
    start = diff["start"] - 1
    end = start + len(diff["added"])
    assert diff["added"] and [s.rstrip("\n") for s in lines[start:end]] == diff["added"]
    for key, text in (("before", lines[:start] + lines[end:]), ("after", lines)):
        assert diff[key] == hashlib.sha256("".join(text).encode()).hexdigest()


def verified(path):
    reports = json.loads(path.read_text(encoding="utf8"))
    assert len(reports) == 14 and {r["language"] for r in reports} == LANGUAGES
    assert len({r["run"] for r in reports}) == len({r["job"] for r in reports}) == 14
    for report in reports:
        check_report(report)
    return reports


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("evidence", type=Path)
    print(f"{len(verified(parser.parse_args().evidence))} profiles, baseline, exact case, full suite, control, logs and diffs passed")
