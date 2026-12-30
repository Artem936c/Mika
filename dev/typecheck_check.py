"""Verify emitted TypeScript maps independently, then exercise the actual Code views."""
import json
import os
from pathlib import Path

from code_evidence import check_log
from figure_check import ROOT, main
from inspection_check import replay, sha


def map_hash(items):
    rows = [[file, *value] for file, value in sorted(items.items())]
    return sha(json.dumps(rows, ensure_ascii=False, separators=(",", ":")))


def validate(report):
    plan = report["plan"]
    types = plan["types"]
    scan = plan["action"] == "scan"
    assert report["verdict"] == ("failed" if scan else "verified")
    assert report["written"] == (plan["action"] == "transfer")
    assert len(report["probes"]) == 1
    probe = report["probes"][0]
    check_log(probe, 0)
    assert probe["program"] == plan["tools"][0]["path"]
    assert probe["args"] == ["--version"]
    assert plan["tools"][1]["path"].endswith("package.json")
    assert plan["tools"][2]["path"].endswith("typescript.js")
    assert all(len(bytes.fromhex(t["sha256"])) == 32 for t in plan["tools"])
    assert all(t["path"].endswith(".d.ts") for t in plan["tools"][3:])
    assert plan["driver"] == (ROOT/"crates/mika-tools/src/project_inspect/typed.cjs").read_bytes().decode()
    assert sha(plan["driver"]) == plan["worker_sha256"]
    assert plan["command"]["executable"] == probe["program"]
    assert plan["command"]["args"] == [
        "--permission", "--allow-fs-read=.", "--no-addons", "--disable-proto=throw",
        "--max-old-space-size=512", "--no-warnings", "typed.cjs",
    ]
    initial = {f["id"]: [f["path"], f["sha256"]] for f in plan["files"]}
    assert len(initial) == len(plan["files"])
    assert all(f["format"] == "typed" for f in plan["files"])
    changes = {c["id"]: c for c in plan["changes"]}
    fixed = {key: [path, changes.get(key, {}).get("next", digest)] for key, (path, digest) in initial.items()}
    assert types["map_sha256"] == map_hash(initial)
    assert types["after_sha256"] == (None if scan else map_hash(fixed))
    phases = ["before", "audit"] if scan else ["before", "target", "full", "audit"]
    assert plan["phases"] == phases == [p["phase"] for p in report["checks"]]
    assert len({check["log"]["folder"] for check in report["checks"]}) == len(phases)
    for stage in report["checks"]:
        before = scan or stage["phase"] == "before"
        audit = stage["phase"] == "audit"
        expected = initial if before else fixed
        order = list(expected)[::-1] if audit else list(expected)
        if stage["phase"] == "target":
            order = [key for key in expected if key in changes]
        assert stage["files"] == order and stage["complete"]
        assert bool(stage["issues"]) == before
        log = stage["log"]
        check_log(log, int(before))
        assert log["program"] == probe["program"] and log["args"] == plan["command"]["args"]
        output = json.loads(log["transcript"]["stdout"])
        assert output["version"] == stage["version"] == (plan["version"] if before else plan["after"])
        assert output["control"] and output["audit"] == audit
        assert output["types"] == {
            "compiler": types["compiler"], "mapped": len(initial), "map_sha256": map_hash(expected)}
        assert [i["id"] for i in output["files"]] == order
        issues = {f["id"]: f["error"] for f in stage["issues"]}
        for row in output["files"]:
            assert row["sha256"] == expected[row["id"]][1]
            assert row["error"] == issues.get(row["id"])
            assert row["ok"] == (row["id"] not in issues)
    assert report["checks"][-1]["issues"] == report["checks"][-2]["issues"]


def review():
    folder = Path(os.environ["MIKA_TEST_TYPESCRIPT"])
    def load(name):
        return json.loads((folder/f"{name}.json").read_text(encoding="utf8"))

    data = load("checkout")
    assert "types" not in data["plain"] and data["plain"]["version"] != data["scan"]["plan"]["version"]
    first = data["scan"]
    assert data["restored"]["restored"]
    assert data["written"]["plan"]["changes"][0]["merged"]
    assert data["source"]["text"].replace("row.amonut", "row.amount") == data["result"]["text"]
    assert sha(data["source"]["text"]) == data["source"]["sha256"]
    assert sha(data["result"]["text"]) == data["result"]["sha256"]
    for key in ("scan", "repaired", "written"):
        run = data[key]
        validate(run)
        assert run["plan"]["tools"] == first["plan"]["tools"]
        before = run["checks"][0]["issues"][0]
        assert before["error"]["code"] == "TS2551"
        assert before["error"]["line"] == (4 if key == "written" else 3)
        assert before["proposed"]["after"].strip() == "return row.amount;"
    boundary = load("boundary")
    validate(boundary)
    assert sum(i["error"]["code"] == "TS_SUPPRESSED" for i in boundary["checks"][0]["issues"]) == 2
    packages = load("packages")
    assert len(packages) >= 3
    for entry in packages:
        report = entry["report"]
        validate(report)
        count = len(report["plan"]["files"])
        first_pass = report["checks"][0]
        print(f"{entry['package']} · {count} sources · {len(first_pass['issues'])} findings · {entry['elapsed_ms']} ms")
    return data


def exercise(browser, url):
    replay(browser, url, review())


if __name__ == "__main__":
    main(exercise)
