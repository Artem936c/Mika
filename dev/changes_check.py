"""Cross-check a disposable Git exercise and replay its native replies in Svelte."""
import hashlib
import json
import os
from pathlib import Path
from code_evidence import check_inputs, check_log
from contract_check import rust_log
from figure_check import ROOT, OUTPUT, main


def validate():
    data=json.loads(Path(os.environ["MIKA_TEST_CHANGES"]).read_text(encoding="utf8"))
    run,preview,receipt=data["run"],data["preview"],data["receipt"]
    assert run["verdict"]=="verified"
    assert preview["ticket"]==receipt["ticket"] and preview["selection"]==receipt["selection"]
    assert receipt["selection"]==dict(profile=0,changes=["fix"],write=True,branch="fix/esc",
        create_branch=True,message="Include boundary")
    assert preview["branch"]==receipt["branch"]
    assert receipt["branch"]["parent"]==data["view"]["git"][0]["head"]
    assert receipt["branch"]["index"]==data["view"]["git"][0]["index_version"]
    assert receipt["written"]==["src/escape.rs"] and not receipt["restored"]
    assert [s["part"] for s in data["catalog"]["fragments"]]==["fix","rename","test","guide"]
    assert data["conflict"]["ticket"] is None and data["conflict"]["views"][0]["blocked"]=="conflict"
    assert "587" in data["conflict"]["views"][0]["current"]
    assert data["post"]["last"]==receipt and data["post"]["undo"]=={"ticket":receipt["ticket"],"paths":receipt["written"]}
    assert data["restored"]["undo"] is None and data["restored"]["last"]["restored"]
    disk,git=preview["views"]
    assert disk["kind"]=="disk" and git["kind"]=="commit"
    assert disk["current"].startswith("\ufeff// after capture\r\n// further local note\r\n// staged owner note\r\n")
    assert "owner" not in git["result"] and "\r" not in git["result"]
    for item in [disk,git]:
        assert item["current"].replace("ms - t < 600","ms - t <= 600")==item["result"]
        assert "let p =" in item["result"] and "prior_press_ms" not in item["result"]
        assert hashlib.sha256(item["base"].encode()).hexdigest()==run["diff"]["before"]
    for probe in receipt["probes"]:
        check_log(probe,0)
    samples=check_inputs()
    folders=set()
    assert [s["kind"] for s in receipt["checked"]]==["disk","commit"]
    assert len({s["version"] for s in receipt["checked"]})==2
    for announced,checked in zip(preview["trees"],receipt["checked"],strict=True):
        for name in ["kind","version","suite"]:
            assert announced[name]==checked[name]
        assert checked["suite"]!=run["suite"] and "tests/contract.rs" not in announced["paths"]
        assert [t["phase"] for t in checked["tests"]]==["full","audit"]
        logs=[]
        for tests,cases in zip(checked["tests"],[samples[:48],samples[48:]],strict=True):
            assert tests["version"]==checked["version"] and tests["suite"]==checked["suite"]
            assert tests["report_complete"] and tests["exit"]==0 and tests["filtered"]==0
            assert len(tests["log"])==1 and all(c["state"]=="passed" for c in tests["cases"])
            rust_log(tests["log"][0],[c[0] for c in cases],{})
            logs+=tests["log"]
        assert len(checked["extra"])==1
        client=checked["extra"][0]
        assert client["version"]==checked["version"] and client["kind"]=="client_after" and client["accepted"]
        rust_log(client["log"],["public_client"],{})
        logs.append(client["log"])
        for command,log in zip(announced["commands"],logs,strict=True):
            assert command["args"]==log["args"] and command["executable"]==log["program"]
            assert "--locked" in log["args"] and "--offline" in log["args"]
            folders.add(log["folder"])
    assert len(folders)==6
    print("Verified one selected fix in two independent trees, six fresh checks, conflict, commit and disk undo.")
    return data


def exercise(browser,url):
    data=validate()
    for lang,width in [("ru",760),("en",1060)]:
        page=browser.new_page(viewport={"width":width,"height":740},reduced_motion="reduce")
        page.set_default_timeout(25000)
        errors=[]
        page.on("pageerror",lambda e:errors.append(str(e)))
        page.goto(url+"?mock=settings&page=project&lang="+lang)
        panel=page.locator(".project-scope")
        panel.wait_for(timeout=150000)
        msg=json.loads((ROOT/f"frontend/src/locales/{lang}.json").read_text(encoding="utf8"))
        page.evaluate("""data=>{
          const api=window.__TAURI_INTERNALS__,invoke=api.invoke.bind(api);
          let active,stage='catalog',issued=false;
          window.actions=[];
          const correct=body=>{
            const selection=data.preview.selection;
            return Object.entries(selection).every(([key,value])=>JSON.stringify(value)===JSON.stringify(body[key]))&&
              Object.keys(body).length===Object.keys(selection).length;
          };
          api.invoke=async(cmd,body,...args)=>{
            if(cmd==='review_project'){active=body.key;return data.view;}
            if(cmd==='project_is_open')return active===body.key;
            if(cmd==='close_project'){active=null;return true;}
            if(cmd==='project_excerpt')return {text:'',truncated:false};
            if(cmd==='project_checks' || cmd==='project_changes'){
              if(active!==body.key)throw 'revoked';
              const r=body.request;
              if(cmd==='project_checks'){
                if(r.action==='profiles')return [{root:0,language:'rust',name:'escape_demo',directory:'',
                  entry:'src/escape.rs',manifest:'Cargo.toml',lock:'Cargo.lock',sdk:'1.70',workspace:null,hints:[]}];
                if(r.action==='status')return {...data.run,verdict:stage==='catalog'?'verified':'changed'};
                throw 'unapproved';
              }
              window.actions.push(r.action);
              if(r.action==='catalog')return data[stage];
              if(r.action==='preview' && correct(r.selection)){
                if(window.conflict)return data.conflict;
                issued=true;
                return data.preview;
              }
              if(r.action==='execute' && issued && r.ticket===data.preview.ticket && correct(r.instruction)){
                issued=false;stage='post';return data.receipt;
              }
              if(r.action==='undo' && stage==='post' && r.ticket===data.receipt.ticket){
                stage='restored';return true;
              }
              throw 'unapproved';
            }
            return invoke(cmd,body,...args);
          };
        }""",data)
        panel.get_by_role("button",name=msg["project.choose"],exact=True).click()
        panel.locator(".checks-tab").click()
        checks=panel.locator("[data-code-checks]")
        checks.get_by_role("button",name=msg["changes.tab"],exact=True).click()
        form=checks.locator("[data-changes]")
        preview=form.locator("[data-change-preview]")
        assert preview.is_disabled()
        form.locator("[data-change-write]").check()
        form.locator("[data-change-part=rename]").check()
        assert preview.is_disabled() and form.get_by_role("status").count()==1
        form.locator("[data-change-part=rename]").uncheck()
        form.locator("[data-change-part=fix]").check()
        form.locator("[data-change-commit]").check()
        assert preview.is_disabled()
        form.locator("[data-change-new]").check()
        form.get_by_label(msg["changes.branch"]).fill("fix/esc")
        form.get_by_label(msg["changes.message"]).fill("Include boundary")
        assert preview.is_enabled()
        assert page.evaluate("window.actions")==["catalog"]
        preview.scroll_into_view_if_needed()
        page.screenshot(path=OUTPUT/f"changes-{lang}.png")
        page.evaluate("window.conflict=true")
        preview.click()
        versions=form.locator("[data-versions]").first
        versions.wait_for()
        assert "587" in versions.inner_text() and len(versions.locator("pre").all())==3
        assert form.locator("[data-change-execute]").count()==0
        page.screenshot(path=OUTPUT/f"conflict-{lang}.png")
        form.locator("[data-change-edit]").click()
        page.evaluate("window.conflict=false")
        preview.click()
        execute=form.locator("[data-change-execute]")
        execute.wait_for()
        assert len(form.locator("[data-versions]").all())==2
        assert page.evaluate("window.actions")==["catalog","preview","preview"]
        versions.locator("summary").click()
        assert "after capture" in versions.inner_text()
        versions.locator("summary").click()
        scope=form.locator("[data-change-scope]").inner_text()
        assert "fix/esc" in scope and "Include boundary" in scope and "src/escape.rs" in scope
        execute.scroll_into_view_if_needed()
        page.screenshot(path=OUTPUT/f"approval-{lang}.png")
        execute.click()
        report=form.locator("[data-change-receipt]")
        report.wait_for()
        assert report.inner_text().count("48/48")==2 and data["receipt"]["branch"]["commit"] in report.inner_text()
        assert checks.evaluate("el=>el.scrollWidth<=el.clientWidth+1")
        page.screenshot(path=OUTPUT/f"receipt-{lang}.png")
        form.locator("[data-change-undo]").click()
        form.get_by_text(msg["changes.restored"],exact=True).wait_for()
        assert form.locator("[data-change-undo]").count()==0
        assert page.evaluate("window.actions")==["catalog","preview","preview","execute","catalog","undo","catalog"]
        panel.get_by_role("button",name=msg["project.close"]).click()
        page.close()
        assert not errors,errors
    print("RU and EN local instruction, dependencies, three versions, explicit transfer and disk-only undo passed.")


if __name__=="__main__":
    main(exercise)
