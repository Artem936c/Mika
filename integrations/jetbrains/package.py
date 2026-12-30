"""Assemble a local plugin from official 243 API compilation output."""
import argparse
from hashlib import sha256
from io import BytesIO
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZipFile, ZipInfo, ZIP_DEFLATED

ROOT = Path(__file__).resolve().parent
META = ROOT / "src/main/resources/META-INF"


def archive(contents):
    buffer = BytesIO()
    with ZipFile(buffer, "w") as out:
        for name, data in sorted(contents.items()):
            out.writestr(ZipInfo(name), data, compress_type=ZIP_DEFLATED)
    result = buffer.getvalue()
    with ZipFile(BytesIO(result)) as check:
        if check.testzip() or contents != {p: check.read(p) for p in check.namelist()}:
            raise ValueError("Invalid plugin archive")
    return result


def package(source):
    with ZipFile(source) as jar:
        files = {name: jar.read(name) for name in jar.namelist() if
                 name.endswith(".class") or name.endswith(".kotlin_module")}
    for name, body in files.items():
        if name.endswith(".kotlin_module"):
            if name != "META-INF/main.kotlin_module":
                raise ValueError("Expected main Kotlin module")
            continue
        if not name.startswith("mika/editor/") or ".." in name or "Test" in name or "Fake" in name:
            raise ValueError("Unexpected code in editor plugin")
        if body[:4] != b"\xca\xfe\xba\xbe" or int.from_bytes(body[6:8], "big") != 65:
            raise ValueError("Build the plugin with Kotlin targeting Java 21")
        if b"com/intellij/xdebugger" in body and name != "mika/editor/DebugTools.class":
            raise ValueError("Optional debugger API must stay isolated")

    descriptor = ET.parse(META / "plugin.xml")
    classes = [item.get("class") for item in descriptor.findall("./actions/action")]
    classes.extend(item.get("serviceImplementation") for item in descriptor.findall("./extensions/projectService"))
    classes.extend(item.get("interface") for item in descriptor.findall("./extensionPoints/extensionPoint"))
    optional = descriptor.findall("./depends[@optional='true']")
    if len(optional) != 11 or len({d.text for d in optional}) != 11:
        raise ValueError("Incomplete product modules")
    for item in optional:
        config = META / item.get("config-file")
        classes.append(ET.parse(config).find("./extensions/module").get("implementation"))
        files["META-INF/" + config.name] = config.read_bytes()
    for name in classes:
        if not name or name.replace(".", "/") + ".class" not in files:
            raise ValueError("Missing plugin class")
    files["META-INF/plugin.xml"] = (META / "plugin.xml").read_bytes()
    files["META-INF/MANIFEST.MF"] = b"Manifest-Version: 1.0\r\n\r\n"
    files["LICENSE.txt"] = (ROOT.parents[1] / "LICENSE").read_bytes()
    path = ROOT / "mika-jetbrains.zip"
    path.write_bytes(archive({"mika-local-editor/lib/mika-local-editor.jar": archive(files)}))
    print(path.name, sha256(path.read_bytes()).hexdigest())


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("input", type=Path, help="Kotlin compiler output for src/main/kotlin")
    package(parser.parse_args().input)
