"""Check the actual local editor bundles against their build products."""
from __future__ import annotations

from argparse import ArgumentParser
from hashlib import sha256
from io import BytesIO
import json
from pathlib import Path
import stat
from xml.etree import ElementTree as ET
from zipfile import ZipFile

ROOT = Path(__file__).resolve().parents[2]
CODE = ROOT / "integrations/vscode"
STUDIO = ROOT / "integrations/visualstudio"
JET = ROOT / "integrations/jetbrains"
CODE_NAME = "mika-local.vsix"
STUDIO_NAME = "mika-visualstudio.vsix"
JET_NAME = "mika-jetbrains.zip"
MAX_BYTES = 8 * 1024 * 1024
RUNTIME = ("extension.js", "editor.js", "wire.js", "pause.js", "debugger.js")


def require(ok: bool, reason: str):
    if not ok:
        raise ValueError(reason)


def contents(blob: bytes) -> dict[str, bytes]:
    """Read in memory. No archive name is ever used as an output path."""
    require(len(blob) <= MAX_BYTES, "oversized package")
    with ZipFile(BytesIO(blob)) as archive:
        items = archive.infolist()
        require(0 < len(items) <= 128, "unexpected file count")
        require(sum(item.file_size for item in items) <= MAX_BYTES, "oversized contents")
        seen = set()
        for item in items:
            name = item.filename
            require(item.orig_filename == name and name.isascii(), "unexpected entry name")
            require(not any(part in ("", ".", "..") for part in name.split("/")), "ambiguous path")
            require(not any(c in name for c in ":\\") and name.casefold() not in seen, "duplicate path")
            mode = stat.S_IFMT(item.external_attr >> 16)
            require(mode in (0, stat.S_IFREG) and not item.flag_bits & 1, "link or encrypted file")
            seen.add(name.casefold())
        return {item.filename: archive.read(item) for item in items}


def compare(files, expected):
    require(files.keys() == expected.keys(), "unexpected or missing files")
    for name in expected:
        require(expected[name] == files[name], f"{name} differs from its local build")


def xml(raw: bytes):
    require(b"<!" not in raw and b"\0" not in raw, "unexpected XML declaration")
    return ET.fromstring(raw.decode("utf-8"))


def check_code(files):
    manifest = json.loads((CODE / "package.json").read_bytes())
    require(manifest["publisher"] == "mika-dev" and manifest["name"] == "mika-local-bridge", "wrong extension")
    require(manifest["main"] == "./out/extension.js" and manifest["extensionKind"] == ["ui"], "wrong host")
    require(not manifest.get("dependencies") and not manifest.get("extensionDependencies"), "external runtime")
    for capability in ("untrustedWorkspaces", "virtualWorkspaces"):
        require(manifest["capabilities"][capability]["supported"] is False, "workspace restrictions missing")
    commands = [entry["command"] for entry in manifest["contributes"]["commands"]]
    require(commands == ["mika.pair", "mika.disconnect"], "wrong editor commands")
    expected = {
        "extension/package.json": (CODE / "package.json").read_bytes(),
        "extension/readme.md": (CODE / "README.md").read_bytes(),
        "extension/LICENSE.txt": (ROOT / "LICENSE").read_bytes(),
        **{f"extension/out/{name}": (CODE / "out" / name).read_bytes() for name in RUNTIME},
    }
    check_vsix(files, expected)
    spec = xml(files["extension.vsixmanifest"])
    identity = spec.find("./{*}Metadata/{*}Identity")
    for key, source in (("Publisher", "publisher"), ("Id", "name"), ("Version", "version")):
        require(identity is not None and identity.get(key) == manifest[source], "wrong VSIX identity")
    properties = spec.findall("./{*}Metadata/{*}Properties/{*}Property")
    values = {item.get("Id"): item.get("Value") for item in properties}
    require(len(values) == len(properties), "duplicate VSIX property")
    require(not spec.findall("./{*}Dependencies/*"), "unexpected VSIX dependency")
    for name, setting in {
        "Engine": manifest["engines"]["vscode"], "ExtensionDependencies": "",
        "ExtensionPack": "", "EnabledApiProposals": "", "ExtensionKind": "ui", "ExecutesCode": "true",
    }.items():
        require(values.get("Microsoft.VisualStudio.Code." + name) == setting, f"wrong {name}")
    targets = spec.findall("./{*}Installation/{*}InstallationTarget")
    require([t.get("Id") for t in targets] == ["Microsoft.VisualStudio.Code"], "wrong VSIX target")
    assets = spec.findall("./{*}Assets/{*}Asset")
    require(len(assets) == 3 and {a.get("Type"): a.get("Path") for a in assets} == {
        "Microsoft.VisualStudio.Code.Manifest": "extension/package.json",
        "Microsoft.VisualStudio.Services.Content.Details": "extension/readme.md",
        "Microsoft.VisualStudio.Services.Content.License": "extension/LICENSE.txt",
    }, "unexpected VSIX assets")
    return f'{manifest["publisher"]}.{manifest["name"]}@{manifest["version"]}'


def check_vsix(files, expected):
    meta = {"extension.vsixmanifest", "[Content_Types].xml"}
    require(files.keys() == expected.keys() | meta, "wrong VSIX contents")
    xml(files["[Content_Types].xml"])
    compare({name: files[name] for name in expected}, expected)


def check_studio(files):
    expected = {
        "MikaBridge.dll": (STUDIO / "bin/Release/net472/MikaBridge.dll").read_bytes(),
        "LICENSE.txt": (ROOT / "LICENSE").read_bytes(),
        "extension.vsixmanifest": (STUDIO / "extension.vsixmanifest").read_bytes(),
    }
    check_vsix(files, expected)
    spec = xml(files["extension.vsixmanifest"])
    target = spec.find("./{*}Installation/{*}InstallationTarget")
    require(target is not None and target.get("Version") == "[17.14,18.0)" and
            target.findtext("{*}ProductArchitecture") == "amd64", "wrong Visual Studio target")
    assets = spec.findall("./{*}Assets/{*}Asset")
    require(len(assets) == 1 and assets[0].get("Type") == "Microsoft.VisualStudio.MefComponent"
            and assets[0].get("Path") == "MikaBridge.dll", "wrong MEF component")
    return "Visual Studio 17.14 x64"


def check_jetbrains(files, compiled: Path):
    jar = "mika-local-editor/lib/mika-local-editor.jar"
    require(set(files) == {jar}, "unexpected JetBrains bundle")
    plugin = contents(files[jar])
    built = contents(compiled.read_bytes())
    classes = {p: data for p, data in built.items() if p.endswith(".class")}
    require("mika/editor/PairingService.class" in classes, "missing pairing service")
    for name, data in classes.items():
        require(name.startswith("mika/editor/") and "Test" not in name and "Fake" not in name,
                "unexpected class")
        require(data[:4] == b"\xca\xfe\xba\xbe" and data[6:8] == b"\0A", "wrong Java target")
    descriptors = {f"META-INF/{p.name}": p.read_bytes()
                   for p in (JET / "src/main/resources/META-INF").glob("*.xml")}
    compare(plugin, {
        **classes, **descriptors, "LICENSE.txt": (ROOT / "LICENSE").read_bytes(),
        "META-INF/MANIFEST.MF": b"Manifest-Version: 1.0\r\n\r\n",
        "META-INF/main.kotlin_module": built["META-INF/main.kotlin_module"],
    })
    descriptor = xml(plugin["META-INF/plugin.xml"])
    modules = descriptor.findall("./depends[@optional='true']")
    require(len(modules) == 11 and len({d.text for d in modules}) == 11, "incomplete optional modules")
    for module in modules:
        item = xml(plugin["META-INF/" + module.get("config-file")]).find("./extensions/module")
        require(item is not None and item.get("implementation").replace(".", "/") + ".class" in classes,
                "unbound product module")
    return f"JetBrains 243, {len(classes)} classes"


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("--compiled", type=Path, help="also check Visual Studio and JetBrains against this main JAR")
    parser.add_argument("--bundles", type=Path, help="read assembled archives from a distribution folder")
    parser.add_argument("--host", action="store_true", help="test VSIX installation on an isolated VS Code desktop")
    args = parser.parse_args()
    checks = [(CODE, CODE_NAME, check_code)]
    if args.compiled:
        checks.extend([(STUDIO, STUDIO_NAME, check_studio),
                       (JET, JET_NAME, lambda items: check_jetbrains(items, args.compiled))])
    for root, name, check in checks:
        with ((args.bundles or root) / name).open("rb") as f:
            binary = f.read(MAX_BYTES + 1)
        files = contents(binary)
        identity = check(files)
        if name == CODE_NAME:
            if args.bundles and args.host:
                require(binary == (CODE / CODE_NAME).read_bytes(), "run only the exact local VSIX")
            package = (binary, files, identity)
        print(name, len(files), sha256(binary).hexdigest(), identity, flush=True)
    if args.host:
        from host import exercise
        exercise(*package)


if __name__ == "__main__":
    main()
