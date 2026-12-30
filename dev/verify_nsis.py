"""Verify the installed payload against the portable binary from the same build."""
from hashlib import sha256
from pathlib import Path
import sys

from package_windows import tinyasr_files


def verify_tinyasr(portable: Path, installed: Path) -> None:
    """Check the helper pin in each GUI plus the models, license and matching source."""
    archive = tinyasr_files(portable.parent / "tinyasr", portable.read_bytes())
    setup = tinyasr_files(installed.parent / "tinyasr", installed.read_bytes())
    if archive != setup:
        raise ValueError("TinyASR contents differ between the installer and ZIP")


def verify(portable: bytes, installed: bytes) -> None:
    # tauri-bundler::patch_binary labels the NSIS payload, then restores the
    # original executable. Require exactly this substitution at the same offset.
    token = b"__TAURI_BUNDLE_TYPE_VAR_UNK"
    nsis = b"__TAURI_BUNDLE_TYPE_VAR_NSS"
    if portable.count(token) != 1:
        raise ValueError("Missing or ambiguous Tauri bundle type")
    if portable.replace(token, nsis, 1) != installed:
        raise ValueError("Unexpected changes to the installed executable")


if __name__ == "__main__":
    portable, installed = map(Path, sys.argv[1:])
    original, setup = portable.read_bytes(), installed.read_bytes()
    verify(original, setup)
    verify_tinyasr(portable, installed)
    print("TinyASR executable, models, licenses and source verified in both copies")
    print("Only the Tauri bundle marker differs (UNK -> NSS)")
    print("Portable EXE SHA256", sha256(original).hexdigest())
    print("Installed EXE SHA256", sha256(setup).hexdigest())
