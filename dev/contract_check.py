"""Verify a Rust contract export independently, then replay the exact reports in the WebView."""
import json
import os
from pathlib import Path
import re
from code_evidence import check_inputs, check_log
from figure_check import ROOT, OUTPUT, main


def strict(events):
    previous = None
    down = False
    for token in events.split():
        if token.startswith("U"):
            down = False
        elif not down and token.startswith("D"):
            ms = int(token[1:])
            if previous is not None and 0 <= ms-previous < 600:
                return ms
            previous = ms
            down = True
    return -1


def rust_log(log, cases, failed, filtered=0):
    check_log(log, 101 if failed else 0)
    output = log["transcript"]["stdout"]
    matches = re.findall(r"^test (\w+) \.\.\. (ok|FAILED|ignored)$", output, re.MULTILINE)
    assert len(matches)==len(cases) and set(matches)=={
        (name,"FAILED" if name in failed else "ok") for name in cases}
    assert f"{len(cases)-len(failed)} passed; {len(failed)} failed; 0 ignored; 0 measured; {filtered} filtered out" in output
    for name,value in failed.items():
        detail=output.split(f"---- {name} stdout ----",1)[1].lstrip().split("\n\n",1)[0]
        assert f"left: {value}" in detail


def validated():
    data=json.loads(Path(os.environ["MIKA_TEST_CONTRACT"]).read_text(encoding="utf8"))
    snapshot,plan,run=data["view"],data["plan"],data["run"]
    assert run["verdict"]=="verified" and run["run"]==plan["ticket"]
    assert plan["contract"]==run["contract"]["plan"]
    assert plan["contract"]["review"]==data["notes"]
    for reply in [plan,run,data["notes"]]:
        assert reply["task_id"]==snapshot["task_id"] and reply["epoch"]==snapshot["epoch"]
    notes={n["finding"]:n for n in data["notes"]["notes"]}
    assert set(notes)=={"boundary","style","old_path"}
    for n in notes.values():
        file=snapshot["files"][n["file"]]
        assert file["path"]==n["path"] and n["sha256"]==file["active"]["sha256"]
        assert 1<=n["first"]<=n["last"]
    assert notes["style"]["first"]<notes["boundary"]["first"]
    assert notes["boundary"]["sample"]=={"id":"at_600","events":"D0 U150 D600","expected":600}
    assert notes["boundary"]["observed"]==-1
    assert "src/gesture.rs" in notes["old_path"]["line"]
    changes=run["diff"]
    assert changes==plan["diff"] and changes["before"]==notes["boundary"]["sha256"]
    assert "ms - t < 600" in changes["removed"][-1]
    assert "ms - t <= 600" in changes["added"][-1] and "prior_press_ms" in changes["added"][0]
    samples=check_inputs()
    baseline=[name for name,_,_ in samples[:48]]
    other=[name for name,_,_ in samples[48:]]
    failed={name:strict(events) for name,events,outcome in samples[:48] if strict(events)!=outcome}
    assert len(failed)==6 and set(failed.values())=={-1}
    assert [(s["id"],s["events"],s["expected"]) for s in run["samples"]]==samples
    assert [test["phase"] for test in run["tests"]]==["before","target","full","audit"]
    assert len(run["probes"])==2
    for probe in run["probes"]:
        check_log(probe,0)
    folders=set()
    for test,names in zip(run["tests"],(baseline,["at_600"],baseline,other)):
        before=test["phase"]=="before"
        target=test["phase"]=="target"
        assert test["report_complete"] and test["suite"]==run["suite"]
        assert test["filter"]==("at_600" if target else None)
        assert test["version"]==(plan["version"] if before else run["tests"][1]["version"])
        assert {c["id"]:c["actual"] for c in test["cases"] if c["state"]=="failed"}==(failed if before else {})
        assert len(test["log"])==1
        log=test["log"][0]
        rust_log(log,names,failed if before else {},47 if target else 0)
        folders.add(log["folder"])
    contract=plan["contract"]
    client=next(f for f in snapshot["files"] if f["path"]=="tests/client.rs")
    assert contract["consumer_sha256"]==client["active"]["sha256"]
    assert "D0 U150 D600" in contract["regression_test"]
    assert "src/escape.rs" in contract["instructions"] and "src/gesture.rs" not in contract["instructions"]
    commands=[s for s in contract["instructions"].splitlines() if s.startswith("cargo ")]
    assert len(commands)==3
    steps=contract["steps"]
    assert [s["kind"] for s in steps]==["client_before","regression_before","before_rename","client_after","regression_after"]
    assert [s["version"] for s in steps[3:]]==[run["tests"][2]["version"]]*2
    assert steps[0]["version"]==run["version"] and len({s["version"] for s in steps})==4
    assert len(run["contract"]["checks"])==5
    for i,(step,result) in enumerate(zip(steps,run["contract"]["checks"])):
        assert step["version"]==result["version"] and step["kind"]==result["kind"] and result["accepted"]
        log=result["log"]
        assert log["args"]==step["command"]["args"] and log["program"]==step["command"]["executable"]
        assert "cargo "+" ".join(log["args"])==commands[[0,1,2,0,1][i]]
        assert "проверка " in log["folder"]
        names=baseline if i==2 else ["public_client" if i in (0,3) else "at_600"]
        rust_log(log,names,{"at_600":-1} if i==1 else {})
        folders.add(log["folder"])
    assert len(folders)==9
    print("Verified 42/48 → 1/1 → 48/48 → 4/4, exact source, client, generated test and README commands in nine fresh trees.")
    return data


def exercise(browser,url):
    data=validated()
    errors=[]
    for language,width in [("ru",760),("en",1060)]:
        page=browser.new_page(viewport={"width":width,"height":740}, reduced_motion="reduce")
        page.on("pageerror",lambda e: errors.append(str(e)))
        page.set_default_timeout(18000)
        page.goto(url+"?mock=settings&page=project&lang="+language)
        panel=page.locator(".project-scope")
        panel.wait_for(timeout=75000)
        msg=json.loads((ROOT/f"frontend/src/locales/{language}.json").read_text(encoding="utf8"))
        page.evaluate("""data=>{
            const api=window.__TAURI_INTERNALS__,invoke=api.invoke.bind(api);
            let active=null, report=null;
            window.attempts=0;
            api.invoke=async(cmd,body,...args)=>{
                if(cmd==='project_exercise' && body.review && body.language==='rust') {
                    active=body.key;
                    return data.view;
                }
                if(cmd==='project_is_open') return body.key===active;
                if(cmd==='close_project'){ active=null; report=null; return true; }
                if(cmd==='project_checks') {
                    if(body.key!==active) throw 'revoked';
                    const r=body.request;
                    if(r.action==='profiles') return [{root:0,language:'rust',name:'escape_demo',directory:'',
                        entry:'src/escape.rs',manifest:'Cargo.toml',lock:'Cargo.lock',sdk:'1.70',workspace:null,hints:[]}];
                    if(r.action==='status') return report;
                    if(r.action==='review') return data.notes;
                    if(r.action==='prepare') return data.plan;
                    if(r.action==='begin' && r.ticket===data.plan.ticket && r.approved && !report) {
                        window.attempts++;
                        report=structuredClone(data.run);
                        if(window.truncated) report.contract.checks.pop();
                        return report.job;
                    }
                    throw 'unapproved';
                }
                return invoke(cmd,body,...args);
            }
        }""",data)
        sample=panel.get_by_role("button",name=msg["contract.sample"])
        sample.click()
        checks=panel.locator("[data-code-checks]")
        notes=checks.locator("[data-contract-findings]")
        notes.locator("summary").first.click()
        assert msg["contract.note_boundary"] in notes.inner_text()
        assert msg["contract.note_style"] in notes.inner_text()
        assert msg["contract.note_old_path"] in notes.inner_text()
        assert page.evaluate("window.attempts")==0
        page.screenshot(path=OUTPUT / f"review-{language}.png")
        assert checks.locator(".start").is_disabled()
        checks.get_by_role("checkbox").check()
        checks.locator(".start").click()
        checks.get_by_text(msg["code.verdict.verified"],exact=True).wait_for()
        assert "D600" in checks.locator(".trace").inner_text()
        assert "prior_press_ms" in checks.locator(".addition").first.inner_text()
        assert "let p" in checks.locator(".deletion").first.inner_text()
        checks.locator(".views").get_by_role("button",name=msg["contract.tab"]).click()
        assert checks.locator(".probe .accepted").count()==5
        checks.locator("[data-code-notes] details").last.locator("summary").click()
        assert "cargo test --locked --offline --test contract" in checks.inner_text()
        checks.locator(".probe").first.scroll_into_view_if_needed()
        page.screenshot(path=OUTPUT / f"contract-{language}.png")
        checks.locator(".stages button").first.click()
        checks.get_by_role("button",name=msg["code.errors"],exact=True).click()
        assert checks.locator(".list button").count()==6
        assert "at_600" in checks.locator(".detail").inner_text()
        assert checks.evaluate("el=>el.scrollWidth<=el.clientWidth+1")
        panel.get_by_role("button",name=msg["project.close"]).click()
        page.evaluate("window.truncated=true")
        sample.click()
        checks.get_by_role("checkbox").check()
        checks.locator(".start").click()
        checks.get_by_text(msg["code.verdict.incomplete"],exact=True).wait_for()
        assert checks.locator(".outcome.good").count()==0 and page.evaluate("window.attempts")==2
        page.close()
    assert not errors,errors
    print("RU and EN review, separate approval, proof, six failures, docs, and truncated response passed.")


if __name__=="__main__":
    main(exercise)
