"""Install and exercise the verified local VSIX in two disposable profiles."""
from __future__ import annotations

import json
import os
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

SETTINGS = {
    "telemetry.telemetryLevel": "off", "update.mode": "none",
    "extensions.autoUpdate": False, "extensions.autoCheckUpdates": False,
    "extensions.ignoreRecommendations": True, "workbench.enableExperiments": False,
    "typescript.disableAutomaticTypeAcquisition": True,
    "security.workspace.trust.startupPrompt": "never",
    "workbench.startupEditor": "none", "window.restoreWindows": "none",
    "files.autoSave": "off", "files.hotExit": "off",
}
SOURCE = '// Время 🕰️\r\nconst held = false;\r\ntest("local", () => {});\r\n'.encode()


def desktop():
    executable = Path(os.environ.get("VSCODE_PATH", ""))
    if not executable.is_absolute() or not executable.is_file():
        raise ValueError("Set VSCODE_PATH to an absolute path to the installed desktop executable")
    executable = executable.resolve(strict=True)
    cli = executable.parent / "resources/app/out/cli.js"
    if not cli.is_file() or os.path.lexists(executable.parent / "data"):
        raise ValueError("An ordinary Windows or Linux desktop installation is required, outside Portable Mode")
    return executable, cli


def environment(root):
    keep = ("PATH", "SYSTEMROOT", "COMSPEC", "WINDIR", "PATHEXT", "LANG", "LC_ALL",
            "DISPLAY", "XAUTHORITY", "WAYLAND_DISPLAY", "XDG_RUNTIME_DIR")
    env = {k: os.environ[k] for k in keep if k in os.environ}
    for name, folder in (
        ("HOME", "home"), ("USERPROFILE", "home"), ("APPDATA", "config"),
        ("LOCALAPPDATA", "local"), ("XDG_CACHE_HOME", "cache"), ("XDG_CONFIG_HOME", "config"),
        ("XDG_DATA_HOME", "user"), ("TMP", "tmp"), ("TEMP", "tmp"), ("TMPDIR", "tmp"),
    ):
        (root / folder).mkdir(exist_ok=True)
        env[name] = str(root / folder)
    return env


def run(args, env, cwd):
    result = subprocess.run(args, env=env, cwd=cwd, stdin=subprocess.DEVNULL, timeout=210,
                            stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    output = result.stdout.decode("utf-8", "replace")
    if result.returncode:
        raise RuntimeError(f"VS Code returned {result.returncode}.\n" + output[-2500:])
    return output


def trial(root, binary, files, identity, restricted):
    executable, cli = desktop()
    env = environment(root)
    profile, extensions = root / "profile", root / "extensions"
    (profile / "User").mkdir(parents=True)
    (profile / "User/settings.json").write_text(json.dumps(SETTINGS), encoding="utf-8")
    extensions.mkdir()
    isolated = [f"--user-data-dir={profile}", f"--extensions-dir={extensions}",
                "--disable-telemetry", "--disable-updates"]
    cli_env = {**env, "ELECTRON_RUN_AS_NODE": "1"}
    archive = root / "mika-local.vsix"
    archive.write_bytes(binary)
    run([executable, cli, *isolated, "--install-extension", archive], cli_env, root)
    listing = run([executable, cli, *isolated, "--list-extensions", "--show-versions"], cli_env, root)
    installed = extensions / identity.replace("@", "-")
    if identity not in listing.splitlines() or not installed.is_dir():
        raise RuntimeError("The local VSIX was not installed in the isolated extension directory")
    for path, data in files.items():
        if path.startswith("extension/out/") and (installed / path.removeprefix("extension/")).read_bytes() != data:
            raise RuntimeError("Installed code differs from the checked VSIX")

    # Only the probe is a development extension. Mika is an ordinary installed package.
    controller = root / "controller"
    controller.mkdir()
    (controller / "package.json").write_text(json.dumps({
        "name": "editor-package-check", "version": "0.0.1", "publisher": "mika-dev",
        "engines": {"vscode": "^1.95.0"}, "capabilities": {"untrustedWorkspaces": {"supported": True}},
    }), encoding="utf-8")
    probe = controller / "test.js"
    probe.write_bytes(Path(__file__).with_name("host.cjs").read_bytes())
    roots = ["first", "second"]
    for sub in roots:
        (root / sub).mkdir()
        (root / sub / "same.js").write_bytes(SOURCE)
    project = root / "sample.code-workspace"
    project.write_text(json.dumps({"folders": [{"path": sub} for sub in roots]}), encoding="utf-8")
    params = {"installed": str(installed), "restricted": restricted, "id": identity.split("@")[0]}
    (controller / "fixture.json").write_text(json.dumps(params), encoding="utf-8")
    output = run([
        executable, *isolated, "--disable-gpu", "--skip-welcome", "--skip-release-notes",
        f"--extensionDevelopmentPath={controller}", f"--extensionTestsPath={probe}",
        *([] if restricted else ["--disable-workspace-trust"]), project,
    ], env, root)
    marker = "MIKA_PACKAGE_OK " + ("restricted" if restricted else "trusted")
    if marker not in output or any((root / name / "same.js").read_bytes() != SOURCE for name in roots):
        raise RuntimeError("Host proof missing or an original changed.\n" + output[-1500:])
    print(marker, flush=True)


def exercise(binary, files, identity):
    for restricted in (True, False):
        with TemporaryDirectory(prefix="mika-vsix-") as name:
            trial(Path(name).resolve(), binary, files, identity, restricted)
