"""Validate one synthetic Rust trial against the archived 0.6.3 database."""
from __future__ import annotations

from argparse import ArgumentParser
from base64 import b64decode
from contextlib import closing
from datetime import datetime, timezone
from gzip import GzipFile
from hashlib import sha256
from io import BytesIO
import json
from pathlib import Path
import re
import sqlite3
import subprocess
import sys
from tempfile import TemporaryDirectory

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
COMMIT = "47a4b7b9a0c6517aa40d54897452910c4c7f0f2b"
MARKER = "MIKA_UPGRADE_REPORT="
# Pin decoded bytes to make comparisons independent of line endings in Git.
SQLITE_SHA = "64a293136f9b4b04c070ce5e5d4753cae6473e474368c5ac0970a7cf76e30032"
BACKUP_SHA = "e82ec58eb795904ff6be3ecd2a7bdc3f4d51531effda31a142e9480ab942dbc6"
CONFIG_SHA = "0149114f50fe958b8afdd3b8f2c68161e1626047426d5b12fe7cce4892e328f8"
TESTS = (
    "upgrade_preserves_skills_not_grants",
    "upgrade_startup_refuses_the_release_without_creating_files",
    "upgrade_unknown_versions_cannot_unlock_an_automatic_category",
    "upgrade_reopening_keeps_new_owner_choices",
    "upgrade_equal_counts_do_not_hide_a_content_change",
    "upgrade_rejects_corrupt_or_future_schema_before_touching_content",
)
CHECKS = [
    "fresh_local_clock", "schema_retry", "content", "torn_backup", "no_grants",
    "repeat", "restored_local_clock", "unknown_blocked", "roundtrip", "rollback",
]


def require(condition: bool, reason: str) -> None:
    if not condition:
        raise ValueError(reason)


def unique_fields(pairs: list[tuple[str, object]]) -> dict:
    fields = dict(pairs)
    require(len(fields) == len(pairs), "duplicate report field")
    return fields


def source() -> tuple[bytes, bytes, bytes]:
    """Never inspect a user profile. Decode only the bundled test case."""
    fixture = json.loads((HERE / "mika-0.6.3.fixture.json").read_bytes())
    require(fixture["version"] == "0.6.3" and fixture["commit"] == COMMIT, "wrong baseline")
    packed = b64decode(fixture["sqlite_gzip"], validate=True)
    with GzipFile(fileobj=BytesIO(packed)) as stream:
        database = stream.read(1 << 20)
    require(len(database) < 1 << 20, "unexpected fixture size")
    backup = b64decode(fixture["backup"], validate=True)
    config = fixture["config_toml"].encode("utf-8")
    require(sha256(database).hexdigest() == SQLITE_SHA, "unexpected release database")
    require(sha256(backup).hexdigest() == BACKUP_SHA, "unexpected release archive")
    require(sha256(config).hexdigest() == CONFIG_SHA, "unexpected release settings")
    return database, backup, config


def prepare_samples(folder: Path) -> None:
    """Write a rehearsal alongside the report. Never replace another run."""
    database, backup, config = source()
    folder.mkdir(mode=0o700)
    for name, data in (
        ("release/mika.db", database),
        ("release/config.toml", config),
        ("dev/release.mikabackup", backup),
    ):
        path = folder / name
        path.parent.mkdir(mode=0o700, exist_ok=True)
        with path.open("xb") as out:
            out.write(data)


def inspect_fixture() -> dict:
    database, backup, config = source()
    profiles = config.splitlines().count(b"[[assistant.custom_personas]]")
    require(profiles == 2, "unexpected profile count")
    require(backup.startswith(b"MIKA-BKP\x01\x00"), "wrong backup format")
    end = 14 + int.from_bytes(backup[10:14], "little")
    header = json.loads(backup[14:end])
    require(header["device"] == "SYNTHETIC" and header["app_version"] == "0.6.3", "not a synthetic backup")
    require(header["encrypted"] is False and header["secrets"] == 0, "unexpected keys")
    with TemporaryDirectory() as tmp:
        path = Path(tmp) / "synthetic.db"
        path.write_bytes(database)
        with closing(sqlite3.connect(path.resolve().as_uri() + "?mode=ro&immutable=1", uri=True)) as db:
            def scalar(statement: str):
                return db.execute(statement).fetchone()[0]

            require(scalar("PRAGMA integrity_check") == "ok" and scalar("PRAGMA user_version") == 9, "bad schema")
            require(scalar("SELECT count(*) FROM rules WHERE decision='allow'") == 1, "missing permission control")
            require(scalar("SELECT count(*) FROM reminders WHERE kind='task' AND done=0") == 1, "missing task control")
            require(scalar("SELECT count(*) FROM triggers WHERE enabled=1") == 1, "missing trigger control")
            counts = {
                "conversations": scalar("SELECT count(*) FROM conversations"),
                "messages": scalar("SELECT count(*) FROM messages"),
                "skills": scalar("SELECT count(*) FROM skills"),
                "instructions": scalar("SELECT count(*) FROM commands"),
                "denies": scalar("SELECT count(*) FROM rules WHERE decision='deny'"),
                "reminders": scalar("SELECT count(*) FROM reminders WHERE kind='remind' AND done=0"),
                "scenarios": scalar("SELECT count(*) FROM triggers"),
            }
    require(list(counts.values()) == [2, 4, 2, 1, 1, 1, 1], "unexpected baseline counts")
    manifest = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    version = re.search(r'^\[workspace\.package\]\s+version\s*=\s*"([^"]+)"', manifest, re.MULTILINE)
    require(version is not None, "missing development version")
    return {
        **counts, "release": "0.6.3", "commit": COMMIT, "current": version[1],
        "sqlite_sha256": sha256(database).hexdigest(), "rollback_sha256": sha256(database).hexdigest(),
        "backup_sha256": sha256(backup).hexdigest(),
        "config_sha256": sha256(config).hexdigest(),
        "schema": [9, 11, 9], "profiles": profiles, "allows": 0, "active_tasks": 0,
        "active_triggers": 0, "automation": False, "keys": 0, "checks": CHECKS,
    }


def validate(output: str) -> dict:
    require("FAILED" not in output and "panicked" not in output, "Rust reported a failure")
    results = re.findall(r"test result: ok\. (\d+) passed; 0 failed; 0 ignored;", output)
    require(len(results) == 1 and int(results[0]) >= len(TESTS), "no complete test result")
    for name in TESTS:
        require(output.count("test upgrade::tests::" + name + " ") == 1, "missing or repeated Rust test")
    records = [line.split(MARKER, 1)[1] for line in output.splitlines() if MARKER in line]
    require(len(records) == 1, "expected exactly one report")
    actual = json.loads(records[0], object_pairs_hook=unique_fields)
    expected = inspect_fixture()
    # Strict equality of serialized values also distinguishes false from 0.
    require(json.dumps(actual, sort_keys=True) == json.dumps(expected, sort_keys=True), "report mismatch")
    return expected


def run() -> None:
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("--from-stdin", action="store_true", help="verify existing unfiltered output instead of running Cargo")
    parser.add_argument("--samples", action="store_true", help="write isolated synthetic Windows rehearsal files")
    opts = parser.parse_args()
    if opts.from_stdin:
        output = sys.stdin.buffer.read().decode("utf-8")
    else:
        completed = subprocess.run(
            ["cargo", "test", "--locked", "-p", "mika-core", "--lib", "upgrade::tests::", "--",
             "--nocapture", "--test-threads=1"],
            cwd=ROOT,
            check=True,
            stdout=subprocess.PIPE,
        )
        output = completed.stdout.decode("utf-8")
    proof = validate(output)
    target = ROOT / "target" / "upgrade"
    target.mkdir(parents=True, exist_ok=True)
    now = datetime.now(timezone.utc)
    path = target / now.strftime("upgrade-%Y%m%dT%H%M%S-%fZ.json")
    with path.open("x", encoding="utf-8") as report:
        json.dump({"recorded_utc": now.isoformat(), "input": "stdin" if opts.from_stdin else "cargo",
                   "verified": proof}, report, indent=2, sort_keys=True)
        report.write("\n")
    print(path)
    if opts.samples:
        folder = path.with_suffix("")
        prepare_samples(folder)
        print(folder)


if __name__ == "__main__":
    run()
