"""Negative cases for the local editor package checks, without launching hosts."""
from io import BytesIO
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch
from zipfile import ZipFile, ZipInfo

import contracts
import host
import packages


def packed(files):
    data = BytesIO()
    with ZipFile(data, "w") as archive:
        for name, body in files:
            archive.writestr(name, body)
    return data.getvalue()


class PackagingTest(unittest.TestCase):
    def test_ambiguous_paths_and_links_are_refused(self):
        link = ZipInfo("plugin.js")
        link.external_attr = 0o120777 << 16
        for bad in ("test/../live.js", "/main.js", "x:y", "Readme", link):
            with self.subTest(name=bad), self.assertRaises(ValueError):
                packages.contents(packed([("readme", b"x"), (bad, b"t")]))
        # Windows ZipFile normalizes backslashes on write. Exercise the actual
        # invalid archive by changing both the local and central file name.
        invalid = packed([("a/b", b"x")]).replace(b"a/b", b"a\\b")
        with self.assertRaises(ValueError):
            packages.contents(invalid)
        self.assertEqual(packages.contents(packed([("out/app.js", b"x")])), {"out/app.js": b"x"})

    def test_mismatch_missing_and_extra_bytes_are_refused(self):
        files = {"a": b"correct", "b": b"correct"}
        packages.compare(files, dict(files))
        for changed in ({"a": b"correct"}, {**files, "a": b"stale"}, {**files, "test.js": b"x"}):
            with self.assertRaises(ValueError):
                packages.compare(changed, files)

    def test_portable_installation_never_receives_the_cli_command(self):
        with TemporaryDirectory() as folder:
            executable = Path(folder).resolve() / "code"
            executable.touch()
            (executable.parent / "resources/app/out").mkdir(parents=True)
            (executable.parent / "resources/app/out/cli.js").touch()
            with patch.dict("os.environ", {"VSCODE_PATH": str(executable)}):
                self.assertEqual(host.desktop()[0], executable)
                (executable.parent / "data").mkdir()
                with self.assertRaises(ValueError):
                    host.desktop()

    def test_controller_receives_only_its_temporary_home_and_no_old_session(self):
        with TemporaryDirectory() as folder:
            root = Path(folder).resolve()
            private = {"SECRET": "test", "VSCODE_PORTABLE": "bad", "VSCODE_IPC_HOOK_CLI": "bad",
                       "MIKA_PAIR_CODE": "bad", "GITHUB_TOKEN": "bad", "NODE_OPTIONS": "bad"}
            with patch.dict("os.environ", {**private, "HOME": "bad", "USERPROFILE": "bad"}):
                environment = host.environment(root)
            self.assertTrue(set(private).isdisjoint(environment))
            for name in ("HOME", "USERPROFILE", "XDG_DATA_HOME", "APPDATA", "LOCALAPPDATA", "TMP"):
                self.assertEqual(Path(environment[name]).parent, root)

    def test_jetbrains_test_jar_cannot_shadow_the_plugin(self):
        classes = {"mika/editor/Fake.class": b"fixture", "mika/editor/BridgeTestKt.class": b"driver"}
        combined = {**classes, "mika/editor/EditorSession.class": b"test build",
                    "mika/editor/Connection.class": b"test wire", "META-INF/MANIFEST.MF": b"ignored"}
        self.assertEqual(contracts.driver_classes(combined), classes)
        with self.assertRaises(ValueError):
            contracts.driver_classes({"mika/editor/EditorSession.class": b"incomplete"})

    def test_real_vsix_injection_and_wrong_target_are_refused(self):
        binary = packages.CODE / "mika-local.vsix"
        if not binary.exists():
            self.skipTest("Run npm run package in integrations/vscode for this case")
        files = packages.contents(binary.read_bytes())
        packages.check_code(files)
        forged = files["extension.vsixmanifest"].replace(b"Microsoft.VisualStudio.Code", b"unknown")
        for changed in (
            {**files, "extension/out/host.test.js": b"x"},
            {**files, "extension/out/extension.js": b"stale"},
            {**files, "extension.vsixmanifest": forged},
            {**files, "extension.vsixmanifest": files["extension.vsixmanifest"].replace(
                b'ExtensionDependencies" Value=""', b'ExtensionDependencies" Value="another.package"')},
            {**files, "extension/package.json": b'{"main":"extra.js"}'},
        ):
            with self.assertRaises(ValueError):
                packages.check_code(changed)


if __name__ == "__main__":
    unittest.main()
