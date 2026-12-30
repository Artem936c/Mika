"""Fixed parse-only worker. Source strings and filenames are never executed."""
import ast
import hashlib
import json
import sys
import warnings


def inspect_source(source, audit):
    # The virtual name is constant. An encoding cookie cannot select a codec
    # because the snapshot has already supplied Unicode, not a byte stream.
    try:
        if audit:
            source = ast.parse(source, "<source>", mode="exec")
        compile(source, "<source>", mode="exec", dont_inherit=True, optimize=0)
    except SyntaxError as error:
        return {
            "line": error.lineno if (error.lineno or 0) > 0 else None,
            "column": error.offset if (error.offset or 0) > 0 else None,
            "code": type(error).__name__,
            "message": error.msg[:320],
        }
    return None


def main():
    warnings.filterwarnings("ignore", category=SyntaxWarning)
    with open("sources.json", encoding="utf-8") as stream:
        request = json.load(stream)
    audit = request["audit"]
    valid = inspect_source("def good(x):\n    return x\n", audit)
    invalid = inspect_source("def bad(x)\n    return x\n", audit)
    control = valid is None and invalid is not None and invalid["line"] == 1
    files = []
    for item in request["files"]:
        if item["format"] != "python":
            raise ValueError("Wrong parser")
        text = item["source"]
        error = inspect_source(text, audit)
        files.append({
            "id": item["id"],
            "sha256": hashlib.sha256(text.encode("utf-8")).hexdigest(),
            "error": error, "ok": error is None,
        })
    print(json.dumps({
        "version": request["version"], "audit": audit,
        "control": control, "files": files,
    }, separators=(",", ":")))
    return int(any(item["error"] for item in files))


if __name__ == "__main__":
    sys.exit(main())
