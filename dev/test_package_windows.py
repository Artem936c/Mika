"""Packaging checks, runnable with Python's standard library on any host."""
from hashlib import sha256
from pathlib import Path
import struct
import tempfile
from unittest import TestCase
from unittest.mock import patch
from zipfile import ZipFile

import package_windows as pkg
import verify_nsis
from verify_nsis import verify


class InstallerTest(TestCase):
    def test_candidate_needs_the_same_bound_offline_kit_in_both_copies(self):
        exe = image(subsystem=3)
        digest = sha256(exe).hexdigest().encode()
        models = {"en-ru-uk.tzf": b"speech", "silero_vad.onnx": b"vad"}
        contents = {
            "tinyasr.exe": exe, **models, "LICENSE": b"license", "LICENSE-EXCEPTION.md": b"extra",
            "source/upstream/src/lib.rs": b"lib", "source/build.py": b"build", "source/main.rs": b"main",
        }
        with tempfile.TemporaryDirectory() as folder, patch.dict(
            "tinyasr.build.MODELS", {k: ("", sha256(v).hexdigest()) for k, v in models.items()}
        ):
            apps = [Path(folder) / variant / "mika-gui.exe" for variant in ("portable", "installed")]
            for app in apps:
                kit = app.parent / "tinyasr"
                for name, data in contents.items():
                    (kit / name).parent.mkdir(parents=True, exist_ok=True)
                    (kit / name).write_bytes(data)
                (kit / "SHA256SUMS.txt").write_text(
                    "".join(f"{sha256(data).hexdigest()}  {name}\n" for name, data in contents.items())
                )
                app.write_bytes(b"MZ" + digest)
            verify_nsis.verify_tinyasr(*apps)
            apps[1].write_bytes(b"MZ")
            with self.assertRaisesRegex(ValueError, "unbound"):
                verify_nsis.verify_tinyasr(*apps)
            apps[1].write_bytes(b"MZ" + digest)
            (kit / "en-ru-uk.tzf").write_bytes(b"damaged")
            with self.assertRaisesRegex(ValueError, "checksum"):
                verify_nsis.verify_tinyasr(*apps)
            (kit / "SHA256SUMS.txt").unlink()
            with self.assertRaisesRegex(ValueError, "manifest"):
                verify_nsis.verify_tinyasr(*apps)

    def test_only_the_nsis_marker_can_change(self):
        raw = b"MZ__TAURI_BUNDLE_TYPE_VAR_UNKpayload"
        installed = b"MZ__TAURI_BUNDLE_TYPE_VAR_NSSpayload"
        verify(raw, installed)
        for original, other in [
            (raw, raw), (raw, installed + b"!"), (raw, installed[:-1]),
            (raw, installed.replace(b"NSS", b"MSI")),
            (raw, installed.replace(b"payload", b"changed")),
            (raw + raw, installed + raw), (b"MZ", b"MZ"),
        ]:
            with self.subTest(other=other), self.assertRaises(ValueError):
                verify(original, other)


def image(*, machine=0x8664, subsystem=2, dll=False):
    # Minimal headers for the fields inspected by the packer, never executed.
    data = bytearray(320)
    data[:2] = b"MZ"
    struct.pack_into("<I", data, 60, 128)
    struct.pack_into("<4sH", data, 128, b"PE\0\0", machine)
    struct.pack_into("<HHH", data, 148, 144, 0x2002 if dll else 2, 0x20B)
    struct.pack_into("<H", data, 220, subsystem)
    return bytes(data)


class PackageTests(TestCase):
    def test_telegram_only_accepts_the_pinned_windows_package(self):
        with tempfile.TemporaryDirectory() as folder:
            fake = Path(folder) / "tdlib.native.win-x64.nupkg"
            with ZipFile(fake, "w") as package:
                package.writestr("runtimes/win-x64/native/tdjson.dll", image(dll=True))
                package.writestr("runtimes/win-x64/native/extra.dll", b"untrusted")
            with self.assertRaisesRegex(ValueError, "TDLib"):
                pkg.telegram_files(fake, b"")

    def test_telegram_digests_match_the_receiver_and_frontend_license(self):
        native = (pkg.ROOT / "crates/mika-tools/src/personal_telegram/native.rs").read_text()
        for dll, digest in pkg.TELEGRAM_DLLS.items():
            self.assertIn(dll, native)
            self.assertIn(digest, native)
        self.assertEqual(len(pkg.TELEGRAM_DLLS), 4)
        self.assertIn("Project Nayuki", (pkg.ROOT / "dev/licenses/qrcodegen-MIT.txt").read_text())

    def test_recognizer_requires_a_pinned_executable_models_and_corresponding_source(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            exe = image(subsystem=3)
            expected = sha256(exe).hexdigest().encode()
            (root / "tinyasr.exe").write_bytes(exe)
            for name in ("source/upstream/src/lib.rs","source/main.rs","source/build.py",
                         "LICENSE","LICENSE-EXCEPTION.md","en-ru-uk.tzf","silero_vad.onnx"):
                (root / name).parent.mkdir(parents=True, exist_ok=True)
                (root / name).write_bytes(b"x")
            sums = "".join(f"{sha256(f.read_bytes()).hexdigest()}  {f.relative_to(root).as_posix()}\n"
                           for f in root.rglob("*") if f.is_file())
            (root/"SHA256SUMS.txt").write_text(sums,encoding="utf8")
            with self.assertRaisesRegex(ValueError, "unbound"):
                pkg.tinyasr_files(root, b"no pin")
            with self.assertRaisesRegex(ValueError, "model"):
                pkg.tinyasr_files(root, expected)
            (root / "LICENSE").unlink()
            with self.assertRaisesRegex(ValueError, "missing|incomplete"):
                pkg.tinyasr_files(root, expected)

    def test_gui_only_for_x64(self):
        pkg.check_image(image())
        pkg.check_image(image(dll=True), dll=True)
        for broken in (b"", b"MZ", image()[:160], image(machine=0xAA64),
                       image(subsystem=3), image(dll=True)):
            with self.subTest(size=len(broken)), self.assertRaises(ValueError):
                pkg.check_image(broken)

    def test_import_table_distinguishes_a_dependency_from_a_log_message(self):
        loader = b"WebView2Loader.dll"
        data = bytearray(image() + bytes(160) + loader + b"\x00")
        self.assertNotIn(loader.lower(), pkg.imports(data))
        struct.pack_into("<H", data, 134, 1)  # section count
        struct.pack_into("<I", data, 260, 2)  # two data directories
        struct.pack_into("<II", data, 272, 4096, 40)
        struct.pack_into("<III", data, 296 + 12, 4096, len(data) - 360, 360)
        struct.pack_into("<I", data, 360 + 12, 4096 + 120)
        self.assertEqual(pkg.imports(data), {loader.lower()})
        struct.pack_into("<I", data, 360 + 12, 9000)
        with self.assertRaises(ValueError):
            pkg.imports(data)

    def test_assets_of_a_different_frontend_are_rejected(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / "assets").mkdir()
            (root / "index.html").write_bytes(b"HTML")
            (root / "assets/index-v1.js").write_bytes(b"JS")
            (root / "assets/mika-intro-a.mp3").write_bytes(b"audio")
            exe = image() + b"/index.html /assets/index-v1.js /assets/mika-intro-a.mp3"
            pkg.check_assets(exe, root, b"audio")
            with self.assertRaises(ValueError):
                pkg.check_assets(exe, root, b"other")
            (root / "assets/index-v2.js").write_bytes(b"new")
            with self.assertRaisesRegex(ValueError, "index-v2"):
                pkg.check_assets(exe, root, b"audio")

    def test_wrong_webview_loader_is_refused(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / "WebView2Loader.dll").write_bytes(image(dll=True))
            sdk = root / "test.nupkg"
            with ZipFile(sdk, "w") as z:
                z.writestr("build/native/x64/WebView2Loader.dll", b"wrong")
            with self.assertRaises(ValueError):
                pkg.webview_files(root, sdk)

    def test_reproducible_zip_verifiable_after_extraction(self):
        with tempfile.TemporaryDirectory() as folder:
            archive = Path(folder) / "test.zip"
            files = {"mika-gui.exe": image(), "LICENSE.txt": b"hello"}
            pkg.write_archive(archive, files)
            first = archive.read_bytes()
            pkg.write_archive(archive, dict(reversed(list(files.items()))))
            self.assertEqual(first, archive.read_bytes())
            self.assertEqual(sha256(first).hexdigest(), Path(str(archive) + ".sha256").read_text().split()[0])
            with ZipFile(archive) as z:
                self.assertIsNone(z.testzip())
                self.assertEqual(set(z.namelist()), set(files) | {"SHA256SUMS.txt"})
                for line in z.read("SHA256SUMS.txt").decode().splitlines():
                    digest, filename = line.split("  ", 1)
                    self.assertEqual(digest, sha256(z.read(filename)).hexdigest())
