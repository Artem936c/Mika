"""Build the private x64 test ZIP from a prebuilt Tauri release. No downloads."""
from argparse import ArgumentParser
from hashlib import sha256
import json
from pathlib import Path
import re
from struct import unpack_from
from tempfile import NamedTemporaryFile
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

ROOT = Path(__file__).resolve().parents[1]
LOADER = "WebView2Loader.dll"
LOADER_SHA = "86545b66cdb0603bc26b626fb9ad610cb6e71f28d468f5ea66df23b03dda96d5"


def check_image(data, *, dll=False, console=False):
    """Catch swapped files, non-x64 targets and debug/console binaries."""
    if len(data) < 64 or data[:2] != b"MZ":
        raise ValueError("Missing DOS header")
    pe, = unpack_from("<I", data, 60)
    if pe < 64 or pe + 94 > len(data) or data[pe:pe + 4] != b"PE\0\0":
        raise ValueError("Missing PE header")
    machine, = unpack_from("<H", data, pe + 4)
    size, flags, magic = unpack_from("<HHH", data, pe + 20)
    subsystem, = unpack_from("<H", data, pe + 92)
    if machine != 0x8664 or magic != 0x20B or size < 70 or pe + 24 + size > len(data):
        raise ValueError("Expected Windows x64 PE32+")
    if not flags & 2 or dll != bool(flags & 0x2000) or (not dll and subsystem != (3 if console else 2)):
        raise ValueError("Unexpected DLL or subsystem, expected the GUI release")


def imports(exe, *, dll=False):
    """Read the PE32+ import directory, not filenames in error messages.
    https://learn.microsoft.com/en-us/windows/win32/debug/pe-format#import-directory-table
    """
    check_image(exe, dll=dll)
    pe, = unpack_from("<I", exe, 60)
    count, = unpack_from("<H", exe, pe + 6)
    size, = unpack_from("<H", exe, pe + 20)
    opt = pe + 24
    if size < 112 or unpack_from("<I", exe, opt + 108)[0] < 2:
        return set()
    if size < 128 or opt + size + 40 * count > len(exe):
        raise ValueError("Incomplete PE section table")
    table, length = unpack_from("<II", exe, opt + 120)
    sections = [unpack_from("<III", exe, opt + size + 40 * i + 12) for i in range(count)]

    def offset(rva, n):
        for base, raw_size, start in sections:
            if base <= rva <= base + raw_size - n and start + raw_size <= len(exe):
                return start + rva - base
        raise ValueError("Import points outside PE sections")

    if not table and not length:
        return set()
    result = set()
    start = offset(table, length)
    for at in range(start, start + length - 19, 20):
        if not any(exe[at:at + 20]):
            return result
        name = offset(unpack_from("<I", exe, at + 12)[0], 1)
        end = exe.find(b"\0", name, name + 261)
        if end <= name:
            raise ValueError("Invalid DLL name")
        result.add(bytes(exe[name:end]).lower())
    raise ValueError("Missing import directory terminator")


def check_assets(exe, dist, sample):
    """Tauri embeds the hashed paths verbatim, even when it compresses payloads."""
    paths = sorted(f.relative_to(dist).as_posix() for f in dist.rglob("*") if f.is_file())
    voices = list((dist / "assets").glob("mika-intro-*.mp3"))
    if len(voices) != 1 or voices[0].read_bytes() != sample:
        raise ValueError("The built voice sample differs from the approved recording")
    if "index.html" not in paths or not any(p.endswith(".js") for p in paths):
        raise ValueError("Incomplete frontend/dist")
    missing = [p for p in paths if ("/" + p).encode() not in exe]
    if missing:
        raise ValueError("Rebuild with tauri/custom-protocol. Missing " + ", ".join(missing))
    return len(paths)


def webview_files(release, sdk):
    data = (release / LOADER).read_bytes()
    check_image(data, dll=True)
    if sha256(data).hexdigest() != LOADER_SHA:
        raise ValueError("Unexpected x64 WebView2Loader.dll, check the SDK version")
    if not sdk:
        raise ValueError("Provide --webview2-sdk Microsoft.Web.WebView2.1.0.3800.47.nupkg")
    with ZipFile(sdk) as bundle:
        if bundle.read("build/native/x64/" + LOADER) != data:
            raise ValueError("The SDK and release loaders do not match")
        return {
            LOADER: data,
            "licenses/WebView2-LICENSE.txt": bundle.read("LICENSE.txt"),
            "licenses/WebView2-NOTICE.txt": bundle.read("NOTICE.txt"),
        }


def tinyasr_files(root, app):
    """Only ship the recognizer paired with this build, plus its source and licenses."""
    from tinyasr.build import MODELS
    manifest = root / "SHA256SUMS.txt"
    if not manifest.is_file() or manifest.is_symlink() or root.is_symlink():
        raise ValueError("TinyASR manifest missing")
    files = {"SHA256SUMS.txt": manifest.read_bytes()}
    for line in files["SHA256SUMS.txt"].decode("utf8").splitlines():
        digest, _, path = line.partition("  ")
        if not re.fullmatch(r"[a-zA-Z0-9_.-]+(?:/[a-zA-Z0-9_.-]+)*", path) or any(
                p in (".", "..") for p in path.split("/")) or path in files:
            raise ValueError("TinyASR unexpected file name")
        target = root / path
        if not target.is_file() or target.is_symlink() or not target.resolve().is_relative_to(root.resolve()):
            raise ValueError("TinyASR file missing")
        data = target.read_bytes()
        if sha256(data).hexdigest() != digest:
            raise ValueError("TinyASR file checksum mismatch")
        files[path] = data
    required = {"tinyasr.exe", "LICENSE", "LICENSE-EXCEPTION.md", *MODELS, "source/main.rs",
                "source/build.py", "source/upstream/src/lib.rs"}
    if not required.issubset(files):
        raise ValueError("TinyASR package incomplete")
    check_image(files["tinyasr.exe"], console=True)
    if sha256(files["tinyasr.exe"]).hexdigest().encode() not in app:
        raise ValueError("TinyASR executable unbound to this app build")
    for name, (_, digest) in MODELS.items():
        if sha256(files[name]).hexdigest() != digest:
            raise ValueError("Unexpected TinyASR model")
    return {"tinyasr/" + name: data for name, data in files.items()}


TELEGRAM_NUPKG = "4b5f600654e90ec284de853874e75745d1f7c89f9e16972166cb2a45a726fd00"
TELEGRAM_DLLS = {
    "tdjson.dll": "7cb20236cf37288d3aac7215dc38d8008bb131663b6e52883a18bc706dacf976",
    "libcrypto-3-x64.dll": "16475399aad4f600ddc657d56ae983aee4a3e68f23b0dce888e26f9be6000906",
    "libssl-3-x64.dll": "d1c203946aa46bc1882f392b9ed07e5fe600f93a69d302af2fa1acaaaa9442bf",
    "libz.dll": "e72b45a2f6ad63bb806313658eb8a31a24cb47018557787f80930b09cf1335cf",
}
TELEGRAM_RUNTIME = {b"vcruntime140.dll", b"msvcp140.dll", b"vcruntime140_1.dll"}


def telegram_files(nupkg, app):
    """Extract only the four native x64 libraries from the pinned TDLib 1.8.72 package."""
    if nupkg.stat().st_size > 64 * 1024 * 1024 or sha256(nupkg.read_bytes()).hexdigest() != TELEGRAM_NUPKG:
        raise ValueError("Expected TDLib 1.8.72 (tdlib.native.win-x64)")
    with ZipFile(nupkg) as package:
        contents = {"licenses/TDLib-BSL-1.0.txt": package.read("LICENSE.txt")}
        dependencies = set()
        for name, digest in TELEGRAM_DLLS.items():
            data = package.read("runtimes/win-x64/native/" + name)
            if sha256(data).hexdigest() != digest or digest.encode() not in app:
                raise ValueError("App and TDLib pins differ for " + name)
            dependencies.update(imports(data, dll=True))
            contents["telegram/" + name] = data
        if not TELEGRAM_RUNTIME <= dependencies:
            raise ValueError("TDLib runtime dependencies changed")
        for name in ["OpenSSL-Apache-2.0.txt", "zlib.txt", "Telegram-NOTICE.txt"]:
            contents["licenses/" + name] = (ROOT / "dev/licenses" / name).read_bytes()
        return contents


def write_archive(archive, files):
    """Use stable ordering and metadata. Publish only a successfully read back ZIP."""
    sums = "".join(f"{sha256(data).hexdigest()}  {name}\r\n" for name, data in sorted(files.items()))
    contents = {**files, "SHA256SUMS.txt": sums.encode()}
    archive.parent.mkdir(parents=True, exist_ok=True)
    with NamedTemporaryFile(dir=archive.parent, delete=False) as handle:
        temp = Path(handle.name)
    try:
        with ZipFile(temp, "w") as z:
            for name, data in sorted(contents.items()):
                item = ZipInfo(name)
                item.create_system = 0
                item.external_attr = 0x20
                z.writestr(item, data, compress_type=ZIP_DEFLATED, compresslevel=7)
        with ZipFile(temp) as z:
            if set(z.namelist()) != set(contents) or any(z.read(p) != b for p, b in contents.items()):
                raise ValueError("Failed to verify ZIP content")
        digest = sha256(temp.read_bytes()).hexdigest()
        temp.replace(archive)
        Path(str(archive) + ".sha256").write_bytes(f"{digest}  {archive.name}\n".encode())
    finally:
        temp.unlink(missing_ok=True)
    return digest


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("release", type=Path, help="Directory containing mika-gui.exe")
    parser.add_argument("--out", type=Path, default=ROOT / "target/packages")
    parser.add_argument("--webview2-sdk", type=Path, help="NuGet package for dynamic WebView2Loader")
    parser.add_argument("--tdlib", type=Path, help="Optional pinned tdlib.native.win-x64.1.8.72.nupkg")
    parser.add_argument("--tinyasr", type=Path, help="Built offline TinyASR folder with source code")
    args = parser.parse_args()
    config = json.loads((ROOT / "crates/mika-gui/tauri.conf.json").read_text(encoding="utf8"))
    version = config["version"]
    if config["productName"] != "Mika Dev" or not re.fullmatch(r"\d+\.\d+\.\d+-(?:dev|rc)\.\d+", version):
        raise ValueError("This script packages Mika Dev test builds only")
    if "-rc." in version and not args.tinyasr:
        parser.error("Release candidates require --tinyasr with the bundled offline recognizer")
    exe = (args.release / "mika-gui.exe").read_bytes()
    dependencies = imports(exe)
    count = check_assets(exe, ROOT / "frontend/dist", (ROOT / "frontend/src/assets/voice/mika-intro.mp3").read_bytes())
    files = {
        "mika-gui.exe": exe,
        "LICENSE.txt": (ROOT / "LICENSE").read_bytes(),
        "licenses/DejaVu-Fonts.txt": (ROOT / "dev/licenses/DejaVu-Fonts.txt").read_bytes(),
        "licenses/dejavu-MIT.txt": (ROOT / "dev/licenses/dejavu-MIT.txt").read_bytes(),
        "licenses/qrcodegen-MIT.txt": (ROOT / "dev/licenses/qrcodegen-MIT.txt").read_bytes(),
        "START-HERE.txt": (ROOT / "dev/WINDOWS.md").read_text(encoding="utf8").replace("\n", "\r\n").encode("utf-8-sig"),
    }
    if args.tdlib:
        files.update(telegram_files(args.tdlib, exe))
    if args.tinyasr:
        files.update(tinyasr_files(args.tinyasr, exe))
    if LOADER.lower().encode() in dependencies:
        files.update(webview_files(args.release, args.webview2_sdk))
    modules = ROOT / "frontend/node_modules"
    for package in ["@fontsource-variable/manrope", "@tauri-apps/api", "@pixiv/three-vrm*", "svelte", "three"]:
        for path in modules.glob(package + "/LICENSE*"):
            if path.is_file():
                files["licenses/" + path.relative_to(modules).as_posix()] = path.read_bytes()
    archive = args.out / f"Mika-Dev-{version}-win-x64.zip"
    digest = write_archive(archive, files)
    print(f"{count} frontend paths found · {len(files)} files verified\n{digest}  {archive.name}")


if __name__ == "__main__":
    main()
