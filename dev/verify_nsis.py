"""Verify the installed payload against the portable binary from the same build."""
from hashlib import sha256
from pathlib import Path
import sys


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
    original, setup = (Path(name).read_bytes() for name in sys.argv[1:])
    verify(original, setup)
    print("Only the Tauri bundle marker differs (UNK -> NSS)")
    print("Portable EXE SHA256", sha256(original).hexdigest())
    print("Installed EXE SHA256", sha256(setup).hexdigest())
