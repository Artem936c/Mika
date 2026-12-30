"""Independently verify a local parser export, then exercise both Code page locales."""
import hashlib
import json
import os
from pathlib import Path

from code_evidence import check_log
from figure_check import OUTPUT, ROOT, main


def sha(text):
    return hashlib.sha256(text.encode("utf8")).hexdigest()


def validate_packages():
    path = os.environ.get("MIKA_TEST_PACKAGES")
    if not path:
        return
    reports = json.loads(Path(path).read_text(encoding="utf8"))
    assert {report["plan"]["language"] for report in reports} == {"typescript", "python"}
    for report in reports:
        plan = report["plan"]
        files = {file["id"]: file for file in plan["files"]}
        assert len(files) == len(plan["files"]) > 10
        assert plan["action"] == "scan" and plan["after"] is None
        assert report["verdict"] == "already_passing" and not report["written"]
        assert [check["phase"] for check in report["checks"]] == ["before", "audit"]
        assert len({check["log"]["folder"] for check in report["checks"]}) == 2
        signatures = []
        for check in report["checks"]:
            audit = check["phase"] == "audit"
            expected = list(reversed(files)) if audit else list(files)
            assert check["complete"] and not check["issues"] and check["files"] == expected
            check_log(check["log"], 0)
            output = json.loads(check["log"]["transcript"]["stdout"])
            assert output["control"] and output["audit"] is audit
            assert output["version"] == plan["version"] == check["version"]
            assert [f["id"] for f in output["files"]] == expected
            assert all(f["ok"] and f["error"] is None for f in output["files"])
            signatures.append({f["id"]: f["sha256"] for f in output["files"]})
        assert signatures[0] == signatures[1]
        print(f"Two complete {plan['language']} parser passes, {len(files)} files.")


def validate():
    validate_packages()
    data = json.loads(Path(os.environ["MIKA_TEST_INSPECTION"]).read_text(encoding="utf8"))
    return validate_report(data, "typescript")


def validate_report(data, language):
    source_name, checker, manifest, marker = {
        "typescript": ("src/lib/chat.ts", "node.cjs", "tsconfig.json", "--permission"),
        "java": ("src/main/java/Prices.java", "Inspector.java", "pom.xml", "-Djava.awt.headless=true"),
        "csharp": ("src/Prices.cs", "Inspector.cs", "Prices.csproj", "/nostdlib+"),
        "rust": ("src/lib.rs", "embedded.rs", "Cargo.toml", "--mika-parse-rust"),
        "go": ("pricing.go", "Inspector.go", "go.mod", "-buildvcs=false"),
    }[language]
    compiled = language in ("go", "csharp")
    first, repaired, saved = (data[name] for name in ["scan", "repaired", "written"])
    source, result = data["source"], data["result"]
    assert source["id"] == result["id"]
    assert source["path"] == result["path"] == source_name
    assert source["sha256"] == sha(source["text"])
    assert result["sha256"] == sha(result["text"])
    issue = first["checks"][0]["issues"][0]
    change = issue["proposed"]
    line = issue["error"]["line"]
    edit = change["line"]
    assert issue["id"] == source["id"] and line == edit + int(language == "rust")
    assert source["text"].splitlines()[edit-1] == change["before"]
    assert result["text"].splitlines()[edit-1] == change["after"]
    assert source["text"].replace(change["before"], change["after"], 1) == result["text"]
    if language == "typescript":
        assert change["after"] == change["before"][:-1] + ");"
    else:
        assert change["after"] == change["before"] + (")" if language == "go" else ";")
        assert line == {"go": 5, "csharp": 4, "java": 3, "rust": 4}[language]
    assert data["restored"]["restored"] and data["restored"]["written"]
    assert len({item["plan"]["ticket"] for item in [first, repaired, saved]}) == 3
    assert len({item["job"] for item in [first, repaired, saved]}) == 3
    assert not data["view"]["network_allowed"]
    assert repaired["plan"]["version"] == first["plan"]["version"]
    assert saved["plan"]["version"] != first["plan"]["version"]
    assert saved["plan"]["after"] != repaired["plan"]["after"]
    assert saved["plan"]["changes"][0]["merged"]
    assert saved["plan"]["changes"][0]["line"] == edit+1
    folders = set()
    commands = 0
    for record, action in [(first, "scan"), (repaired, "repair"), (saved, "transfer")]:
        plan = record["plan"]
        scan, write = action == "scan", action == "transfer"
        assert plan["action"] == action and record["written"] is write
        assert record["verdict"] == ("failed" if scan else "verified")
        assert plan["task_id"] == data["view"]["task_id"] and plan["epoch"] == data["view"]["epoch"]
        assert plan["language"] == data["profiles"][plan["profile"]]["language"] == language
        assert plan["worker_sha256"] == sha(plan["driver"])
        bundled = ROOT / "crates/mika-tools/src/project_inspect" / checker
        assert plan["driver"] == bundled.read_bytes().decode("utf8")
        assert manifest in {f["path"] for f in plan["configs"]}
        if language == "typescript":
            assert "package.json" in {f["path"] for f in plan["configs"]}
            assert {f["path"] for f in plan["files"]} == {
                source_name, "src/lib/chat.test.ts", "src/side-effects.mjs"}
            assert plan["command"]["args"] == [
                "--permission", "--allow-fs-read=.", "--no-addons", "--disable-proto=throw",
                "--max-old-space-size=256", "--no-warnings", "--experimental-vm-modules", "node.cjs",
            ]
        else:
            assert len(plan["files"]) == (3 if language == "rust" else 2)
        assert not any(f["path"].startswith(".") for f in plan["files"])
        assert plan["tools"] == first["plan"]["tools"]
        assert plan["command"]["product"] == (language == "go")
        sdk = plan["tools"][0]["path"]
        if language != "go":
            assert plan["command"]["executable"] == sdk
        probes = {"go": [["version"], ["env", "GOTELEMETRY"]], "java": [["-version"]],
                  "rust": [[marker, "--version"]]}
        assert [log["args"] for log in record["probes"]] == probes.get(language, [["--version"]])
        for probe in record["probes"]:
            check_log(probe, 0)
            assert probe["program"] == sdk
            assert probe["folder"] not in folders
            folders.add(probe["folder"])
        if language == "go":
            assert record["probes"][1]["transcript"]["stdout"].strip() == "off"
        if language == "rust":
            assert record["probes"][0]["transcript"]["stdout"].strip() == "syn 2.0.119"
            assert plan["command"]["args"] == [marker]
            assert "build" not in record
        elif compiled:
            setup, digest = plan["setup"], record["product_sha256"]
            assert digest == first["product_sha256"] and len(bytes.fromhex(digest)) == 32
            assert setup["reuse"] == (None if scan else digest)
            assert setup["build"] == first["plan"]["setup"]["build"]
            assert setup["build"]["args"][-1] == checker and marker in setup["build"]["args"]
            assert setup["build"]["executable"] == sdk and not setup["build"]["product"]
            if scan:
                build = record["build"]
                check_log(build, 0)
                assert build["args"] == setup["build"]["args"] and build["program"] == sdk
                assert not build["transcript"]["stdout"] and not build["transcript"]["stderr"]
                assert build["folder"] not in folders
                folders.add(build["folder"])
            else:
                assert "build" not in record
        else:
            assert marker in plan["command"]["args"] and plan["command"]["args"][-1] == checker
            assert "build" not in record and "product_sha256" not in record
        phases = ["before", "audit"] if scan else ["before", "target", "full", "audit"]
        assert plan["phases"] == phases == [p["phase"] for p in record["checks"]]
        ids = [f["id"] for f in plan["files"]]
        for step in record["checks"]:
            audit = step["phase"] == "audit"
            old = scan or step["phase"] == "before"
            expected = [source["id"]] if step["phase"] == "target" else ids[::-1] if audit else ids
            assert step["complete"] and step["files"] == expected
            assert step["version"] == (plan["version"] if old else plan["after"])
            log = step["log"]
            commands += 1
            if language == "go":
                name = plan["command"]["executable"]
                assert name in ("Inspector", "Inspector.exe")
                assert log["program"].replace("\\", "/") == log["folder"].replace("\\", "/") + "/" + name
                assert log["args"] == []
            else:
                assert log["program"] == plan["command"]["executable"]
            assert log["args"] == plan["command"]["args"]
            assert log["folder"] not in folders
            folders.add(log["folder"])
            check_log(log, int(old))
            assert not log["transcript"]["stderr"]
            out = json.loads(log["transcript"]["stdout"])
            assert out["control"] and out["audit"] is audit and out["version"] == step["version"]
            assert [f["id"] for f in out["files"]] == expected
            assert len(step["issues"]) == int(old)
            for entry in out["files"]:
                selected = entry["id"] == source["id"]
                assert entry["ok"] is not (selected and old)
                if selected:
                    text = source["text"] if old else result["text"]
                    assert entry["sha256"] == sha(("// Owner note\n" if write else "") + text)
                    if old:
                        assert entry["error"] == step["issues"][0]["error"]
                        assert entry["error"]["line"] == line+int(write)
                else:
                    assert entry["sha256"] == next(f["sha256"] for f in plan["files"] if f["id"] == entry["id"])
    print(f"Verified {commands} {language} clean-folder parser commands, two source versions, owner merge, write and undo.")
    return data


def exercise(browser, url):
    if os.environ.get("MIKA_TEST_INSPECTION") or not os.environ.get("MIKA_TEST_RUST_INSPECTION"):
        replay(browser, url, validate())
    if rust := os.environ.get("MIKA_TEST_RUST_INSPECTION"):
        packet = json.loads(Path(rust).read_text(encoding="utf8"))
        replay(browser, url, validate_report(packet, "rust"))
    if folder := os.environ.get("MIKA_TEST_INSPECTION_SDK"):
        for language in ("java", "go", "csharp"):
            packet = json.loads((Path(folder) / f"{language}.json").read_text(encoding="utf8"))
            replay(browser, url, validate_report(packet, language))


def replay(browser, url, data):
    language = data["scan"]["plan"]["language"]
    typed = "types" in data["scan"]["plan"]
    prefix = "types-" if typed else "" if language == "typescript" else language + "-"
    issue = data["scan"]["checks"][0]["issues"][0]
    for lang, width in [("ru", 760), ("en", 1060)]:
        errors = []
        page = browser.new_page(viewport={"width": width, "height": 740}, reduced_motion="reduce")
        page.set_default_timeout(35000)
        page.on("pageerror", lambda error: errors.append(str(error)))
        page.goto(url+"?mock=settings&page=project&lang="+lang)
        panel = page.locator(".project-scope")
        panel.wait_for(timeout=150000)
        msg = json.loads((ROOT/f"frontend/src/locales/{lang}.json").read_text(encoding="utf8"))
        page.evaluate("""data=>{
          const api=window.__TAURI_INTERNALS__,invoke=api.invoke.bind(api);
          const file=data.source.id;
          let active,stage=null,pending=null;
          window.calls=[];
          api.invoke=async(cmd,body,...args)=>{
            if(cmd==='review_project'){active=body.key;return data.view;}
            if(cmd==='project_is_open')return active===body.key;
            if(cmd==='close_project'){active=null;return true;}
            if(cmd==='project_excerpt')return {text:'',truncated:false};
            if(cmd==='project_checks' || cmd==='project_inspection'){
              if(active!==body.key)throw 'revoked';
              const r=body.request;
              if(cmd==='project_checks'){
                if(r.action==='profiles')return data.profiles;
                if(r.action==='status')return null;
                if(r.action==='prepare')throw 'untrusted';
                throw 'unapproved';
              }
              window.calls.push(r.action);
              if(r.action==='status'){
                if(!stage)return null;
                const reply=structuredClone(data[stage]);
                if(window.cut)reply.checks.pop();
                return reply;
              }
              if(r.action==='receipt')return null;
              if(r.action==='source' && r.file===file && r.run===data[stage].plan.ticket){
                return r.phase==='before'?data.source:data.result;
              }
              if(r.action==='plan' && r.profile===data.scan.plan.profile){
                if(data.plain){pending='syntax';return data.plain;}
                pending='scan';return data.scan.plan;
              }
              if(r.action==='typecheck' && data.plain && r.profile===data.scan.plan.profile){
                pending='scan';return data.scan.plan;
              }
              if(r.action==='repair' && stage==='scan' && r.run===data.scan.plan.ticket &&
                  r.files.length===1 && r.files[0]===file){pending='repaired';return data.repaired.plan;}
              if(r.action==='transfer' && stage==='repaired' && r.run===data.repaired.plan.ticket){
                pending='written';return data.written.plan;
              }
              if(r.action==='stop' && pending && r.ticket===data[pending].plan.ticket){pending=null;return true;}
              if(r.action==='begin' && pending && r.ticket===data[pending].plan.ticket && r.approved===true){
                stage=pending;pending=null;return data[stage].job;
              }
              if(r.action==='undo' && stage==='written' && r.ticket===data.written.plan.ticket && r.approved===true){
                stage='restored';return true;
              }
              throw 'unapproved';
            }
            return invoke(cmd,body,...args);
          };
        }""", data)
        panel.get_by_role("button", name=msg["project.choose"], exact=True).click()
        panel.locator(".checks-tab").click()
        inspection = panel.locator("[data-inspection]")
        begin = inspection.locator("[data-inspect-begin]")
        approve = inspection.locator("[data-inspect-consent]")
        transfer = inspection.locator("[data-inspect-transfer]")
        before = inspection.locator("[data-inspect-report=failed]")
        done = inspection.locator("[data-inspect-report=verified]")
        row = inspection.locator(f'[data-inspect-row="{issue["id"]}"]')
        plan = inspection.locator("[data-inspection-plan=scan]")
        try:
            plan.wait_for()
            assert begin.is_disabled() and page.evaluate("window.calls") == ["status", "receipt", "plan"]
            if typed:
                assert "node.cjs" in plan.inner_text()
                inspection.locator("[data-inspect-types]").click()
                plan.get_by_text(msg["parser.types_scan"], exact=True).wait_for()
                assert begin.is_disabled() and "begin" not in page.evaluate("window.calls")
                assert "typed.cjs" in plan.inner_text()
                assert "TypeScript " + data["scan"]["plan"]["types"]["compiler"] in plan.inner_text()
            elif language == "typescript":
                assert "--permission" in plan.inner_text() and "node.cjs" in plan.inner_text()
            elif language == "rust":
                assert "--mika-parse-rust" in plan.inner_text()
            elif language == "java":
                assert "Inspector.java" in plan.inner_text()
            else:
                checker = "Inspector.go" if language == "go" else "Inspector.cs"
                assert checker in plan.locator("[data-inspect-build]").inner_text()
            page.screenshot(path=OUTPUT/f"parser-{prefix}plan-{lang}.png")
            inspection.locator("[data-inspect-decline]").click()
            inspection.get_by_text(msg["parser.stopped"], exact=True).wait_for()
            assert "begin" not in page.evaluate("window.calls")
            inspection.get_by_role("button", name=msg["parser.fresh"], exact=True).click()
            approve.check()
            begin.click()
            before.wait_for()
            assert issue["error"]["message"] in before.inner_text()
            page.screenshot(path=OUTPUT/f"parser-{prefix}diagnostic-{lang}.png")
            row.click()
            mark = inspection.locator(".hot")
            mark.wait_for()
            assert mark.get_attribute("data-inspect-line") == str(issue["error"]["line"])
            assert mark.locator("code").text_content() == data["source"]["text"].splitlines()[issue["error"]["line"]-1]
            page.screenshot(path=OUTPUT/f"parser-{prefix}source-{lang}.png")
            inspection.locator("[data-inspect-back]").click()
            repair = inspection.locator("[data-inspect-repair]")
            choices = before.get_by_role("checkbox")
            choices.uncheck()
            assert repair.is_disabled()
            choices.check()
            repair.click()
            if language in ("go", "csharp"):
                inspection.locator("[data-inspect-reuse]").wait_for()
                assert not inspection.locator("[data-inspect-build]").count()
                assert data["scan"]["product_sha256"] in inspection.inner_text()
            assert begin.is_disabled()
            approve.check()
            begin.click()
            done.wait_for()
            transfer.wait_for()
            assert len(done.locator("[data-inspect-pass]").all()) == 4
            page.screenshot(path=OUTPUT/f"parser-{prefix}repaired-{lang}.png")
            row.click()
            mark.wait_for()
            assert mark.locator("code").text_content() == issue["proposed"]["after"]
            inspection.locator("[data-inspect-back]").click()
            page.evaluate("window.cut=true")
            panel.locator(".tabs > button").first.click()
            panel.locator(".checks-tab").click()
            inspection.locator("[data-inspect-report=incomplete]").wait_for()
            assert not transfer.count()
            page.evaluate("window.cut=false")
            panel.locator(".tabs > button").first.click()
            panel.locator(".checks-tab").click()
            transfer.click()
            inspection.get_by_text(msg["parser.merged"], exact=True).wait_for()
            approve.check()
            assert begin.is_disabled()
            inspection.locator("[data-inspect-write]").check()
            begin.click()
            inspection.get_by_text(msg["parser.published"], exact=True).wait_for()
            inspection.locator("[data-inspect-undo]").click()
            inspection.get_by_text(msg["parser.restored"], exact=True).wait_for()
            assert inspection.evaluate("el=>el.scrollWidth<=el.clientWidth+1")
            calls = page.evaluate("window.calls")
            assert calls.count("begin") == 3 and calls.count("undo") == 1 and calls.count("source") == 2
            panel.get_by_role("button", name=msg["project.close"], exact=True).click()
            assert not errors, errors
        except Exception:
            page.screenshot(path=OUTPUT/f"parser-{prefix}error-{lang}.png")
            print("Browser errors", errors, page.evaluate("window.calls"))
            raise
        finally:
            page.close()
    print("RU and EN parser preview, source lines, selected repair, truncated result, owner merge and undo passed.")


if __name__ == "__main__":
    main(exercise)
