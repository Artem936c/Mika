"""Assemble the local x64 MEF extension with no IDE or developer files."""
from hashlib import sha256
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZipFile, ZipInfo, ZIP_DEFLATED

ROOT = Path(__file__).resolve().parent
TYPES = b"""<?xml version="1.0" encoding="utf-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="vsixmanifest" ContentType="text/xml" />
  <Default Extension="txt" ContentType="text/plain" />
  <Default Extension="dll" ContentType="application/octet-stream" />
</Types>
"""


def package():
    name = "MikaBridge.dll"
    dll = (ROOT / "bin" / "Release" / "net472" / name).read_bytes()
    manifest = (ROOT / "extension.vsixmanifest").read_bytes()
    schema = ET.fromstring(manifest)
    assets = schema.findall("./{*}Assets/{*}Asset")
    identity = schema.find("./{*}Metadata/{*}Identity")
    version = ET.parse(ROOT / "MikaBridge.csproj").findtext("PropertyGroup/Version")
    if (len(assets) != 1 or assets[0].get("Path") != name or
            assets[0].get("Type") != "Microsoft.VisualStudio.MefComponent" or
            identity is None or identity.get("Version") != version):
        raise ValueError("Check the managed extension identity and MEF asset.")
    if not dll.startswith(b"MZ") or not all(part in dll for part in (
            b"IWpfTextViewMarginProvider", b"EditorMargin", b"VisualStudioEditor", b"EditorSession")):
        raise ValueError("Build the MikaBridge Release assembly first.")
    files = {"extension.vsixmanifest": manifest, "[Content_Types].xml": TYPES, name: dll,
             "LICENSE.txt": (ROOT.parents[1] / "LICENSE").read_bytes()}
    path = ROOT / "mika-visualstudio.vsix"
    with ZipFile(path, "w") as out:
        for filename, data in files.items():
            out.writestr(ZipInfo(filename), data, compress_type=ZIP_DEFLATED)
    with ZipFile(path) as archive:
        if archive.testzip() or files != {p: archive.read(p) for p in archive.namelist()}:
            raise ValueError("Corrupt package")
    print(path.name, sha256(path.read_bytes()).hexdigest())


if __name__ == "__main__":
    package()
