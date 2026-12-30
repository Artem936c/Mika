"""Exercise only the verifier, with fabricated output and bundled synthetic data."""
from hashlib import sha256
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

import report


def sample(proof: str | None = None) -> str:
    passed = [f"test upgrade::tests::{name} ... ok" for name in report.TESTS]
    return "\n".join([
        *passed,
        report.MARKER + (proof or json.dumps(report.inspect_fixture())),
        f"test result: ok. {len(passed)} passed; 0 failed; 0 ignored; 0 measured;",
    ])


class ReportTest(unittest.TestCase):
    def test_binds_records_to_a_complete_run(self):
        valid = sample()
        self.assertEqual(report.validate(valid)["schema"], [9, 11, 9])
        for damaged in (
            valid + valid,
            valid.replace(report.TESTS[0], "something_else"),
            valid.replace("0 failed", "1 failed"),
            valid.replace('"active_tasks": 0', '"active_tasks": 1'),
            valid.replace('"automation": false', '"automation": 0'),
            valid.replace('"allows": 0', '"allows": 99, "allows": 0'),
            valid.replace('"allows": 0', '"private": "x", "allows": 0'),
            valid.replace('"schema": [9, 11, 9]', '"schema": [9, 11, 11]'),
        ):
            with self.assertRaises(ValueError):
                report.validate(damaged)

    def test_rehearsal_creates_only_the_expected_files_and_never_overwrites(self):
        with TemporaryDirectory() as tmp:
            folder = Path(tmp) / "example"
            recorded = report.inspect_fixture()
            report.prepare_samples(folder)
            expected = {
                "release/config.toml": "config_sha256",
                "release/mika.db": "sqlite_sha256",
                "dev/release.mikabackup": "backup_sha256",
            }
            files = {p.relative_to(folder).as_posix() for p in folder.rglob("*") if p.is_file()}
            self.assertEqual(files, set(expected))
            for name, checksum in expected.items():
                self.assertEqual(sha256((folder / name).read_bytes()).hexdigest(), recorded[checksum])
            with self.assertRaises(FileExistsError):
                report.prepare_samples(folder)


if __name__ == "__main__":
    unittest.main()
