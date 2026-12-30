"""Check the native local build and replay each consent in both Code-page locales."""
import hashlib
import json
import os
from pathlib import Path
import zipfile
from code_evidence import check_log
from figure_check import ROOT, OUTPUT, main


def digest(data):
    return hashlib.sha256(data).hexdigest()


def validate():
    folder=Path(os.environ["MIKA_TEST_RELEASE"])
    data=json.loads((folder/"report.json").read_text(encoding="utf8"))
    package,plan=data["package"],data["build"]
    edition=package["edition"]
    assert data["run"]["verdict"]=="verified" and data["initial"]["current"]==plan["edition"]==edition
    assert data["built"]["release"]==package and package["ticket"]==plan["ticket"]
    assert edition["origin"]=="commit" and edition["version"]!=data["run"]["tests"][2]["version"]
    assert edition["version"]==edition["source"]["change"]["version"]
    assert edition["source"]["change"]["files"]==["src/escape.rs"]
    assert len(edition["source"]["change"]["commits"])==1
    assert data["view"]["git"][0]["head"]==edition["source"]["change"]["parent"]
    archive=folder/"release.zip"
    assert archive.stat().st_size==package["archive"]["bytes"]<20*1024*1024
    assert digest(archive.read_bytes())==package["archive"]["sha256"]
    product=package["product"]
    assert product["name"] in ("bin/mika-esc","bin/mika-esc.exe")
    with zipfile.ZipFile(archive) as z:
        names={"README.md","SHA256SUMS",product["name"],"source/src/bin/mika-esc.rs"}
        sources={"Cargo.lock","Cargo.toml","src/escape.rs","src/lib.rs","tests/gestures.rs"}
        assert sources=={f["name"] for f in edition["files"]}
        names.update("source/"+name for name in sources)
        assert len(names)==len(z.namelist()) and set(z.namelist())==names
        assert all(i.compress_type==zipfile.ZIP_STORED for i in z.infolist())
        expected="".join(f"{digest(z.read(name))}  {name}\n" for name in sorted(names-{"SHA256SUMS"}))
        assert z.read("SHA256SUMS").decode()==expected
        assert z.read("README.md").decode()==plan["instructions"]==package["instructions"]
        assert z.read("source/src/bin/mika-esc.rs").decode()==plan["driver"]
        assert z.read("source/src/escape.rs")==(
            ROOT/"crates/mika-tools/src/project_examples/templates/escape.rs.in").read_bytes()
        assert b"owner draft" not in z.read("source/src/escape.rs")
        source_bytes=bytearray()
        for f in sorted(edition["files"],key=lambda item:item["name"]):
            payload=z.read("source/"+f["name"])
            assert f["bytes"]==len(payload) and f["sha256"]==digest(payload)
            source_bytes.extend(f["name"].encode()+b"\0"+digest(payload).encode())
        assert digest(source_bytes)==edition["version"]
        binary=z.read(product["name"])
        assert len(binary)==product["bytes"] and digest(binary)==product["sha256"]
        assert all(path.encode() not in binary for path in data["view"]["roots"])
    assert len(package["runs"])==2
    assert product["sha256"]==package["runs"][0]["sha256"]
    commands=plan["commands"]
    assert len(commands)==3 and commands[2]["product"] and not commands[2]["args"]
    for cmd in commands[:2]:
        assert "rustc "+" ".join(cmd["args"]) in package["instructions"]
    assert plan["expected"]==package["expected"]==f"mika-esc {edition['version']} 600 -1"
    for probe in package["probes"]:
        check_log(probe,0)
    folders=set()
    for attempt in package["runs"]:
        for key,cmd in zip(["library","build","smoke"],commands,strict=True):
            log=attempt[key]
            check_log(log,0)
            assert log["folder"]==attempt["build"]["folder"]
            assert log["args"]==cmd["args"]
            if key=="smoke":
                assert Path(log["program"]).name==cmd["executable"]
                assert log["transcript"]["stdout"].strip()==package["expected"]
            else:
                assert log["program"]==cmd["executable"]
        folders.add(attempt["build"]["folder"])
    assert len(folders)==2
    assert data["built"]["pushes"]==data["built"]["requests"]==0
    assert data["sent"]["pushes"]==1 and data["sent"]["requests"]==0
    assert data["retained"]["requests"]==0 and data["retained"]["release"]==package
    assert data["final"]["requests"]==data["final"]["pushes"]==1
    assert data["offer"]["operation"]==data["sending"]["operation"]==data["accepted"]["operation"]
    assert data["proposal"]["operation"]==data["requesting"]["operation"]==data["registered"]["operation"]
    assert data["sending"]["state"]==data["requesting"]["state"]=="unknown"
    assert data["accepted"]["state"]==data["registered"]["state"]=="accepted"
    assert data["refusal"]["state"]=="declined" and data["final"]["release"]==package
    assert len({data[key]["ticket"] for key in ["offer","denied","proposal"]})==3
    assert data["offer"]["operation"]["address"]=="local://mika/first"
    assert data["proposal"]["operation"]["change"]==edition["source"]["change"]
    print("Verified the archive inventory, two clean builds and smoke runs, one simulated push and one simulated PR.")
    return data


def exercise(browser,url):
    data=validate()
    for lang,width in [("ru",760),("en",1060)]:
        page=browser.new_page(viewport={"width":width,"height":740},reduced_motion="reduce")
        errors=[]
        page.on("pageerror",lambda e:errors.append(str(e)))
        page.set_default_timeout(30000)
        page.goto(url+"?mock=settings&page=project&lang="+lang)
        panel=page.locator(".project-scope")
        panel.wait_for(timeout=150000)
        msg=json.loads((ROOT/f"frontend/src/locales/{lang}.json").read_text(encoding="utf8"))
        page.evaluate("""data=>{
          const api=window.__TAURI_INTERNALS__,invoke=api.invoke.bind(api);
          let active,stage='initial',pending=null;
          window.actions=[];
          const exact=(a,b)=>Object.keys(a).length===Object.keys(b).length &&
            Object.entries(a).every(([k,v])=>v===b[k]);
          api.invoke=async(cmd,body,...args)=>{
            if(cmd==='review_project'){active=body.key;return data.view;}
            if(cmd==='project_is_open')return active===body.key;
            if(cmd==='close_project'){active=null;return true;}
            if(cmd==='project_excerpt')return {text:'',truncated:false};
            if(cmd==='project_checks' || cmd==='project_publish'){
              if(active!==body.key)throw 'revoked';
              const r=body.request;
              if(cmd==='project_checks'){
                if(r.action==='profiles')return [{root:0,language:'rust',name:'escape_demo',directory:'',
                  entry:'src/escape.rs',manifest:'Cargo.toml',lock:'Cargo.lock',sdk:'1.70',workspace:null,hints:[]}];
                if(r.action==='status')return data.run;
                throw 'unapproved';
              }
              window.actions.push(r.action);
              if(r.action==='status'){
                const reply=structuredClone(data[stage]);
                if(window.cut)reply.release.runs.pop();
                return reply;
              }
              if(r.action==='plan' && stage==='initial')return data.build;
              if(r.action==='build' && r.approved && r.ticket===data.build.ticket && stage==='initial'){
                stage='built';return data.package;
              }
              if(r.action==='save' && r.archive===data.package.archive.sha256)return true;
              if(r.action==='offer'){
                const offered=stage==='built'?data.offer:stage==='sent'?data.denied:stage==='retained'?data.proposal:null;
                if(!offered || !exact(offered.intent,r.intent))throw 'changed';
                if(window.bad){const altered=structuredClone(offered);altered.operation.address='local://mika/second';return altered;}
                pending=offered;return offered;
              }
              if(r.action==='confirm' && pending && r.ticket===pending.ticket && exact(r.intent,pending.intent)){
                pending=null;
                if(stage==='built' && r.approved){stage='unknown';return data.sending;}
                if(stage==='sent' && !r.approved){stage='retained';return data.refusal;}
                if(stage==='retained' && r.approved){stage='lost';return data.requesting;}
              }
              if(r.action==='reconcile'){
                if(stage==='unknown'){stage='sent';return data.accepted;}
                if(stage==='lost'){stage='final';return data.registered;}
              }
              throw 'unapproved';
            }
            return invoke(cmd,body,...args);
          };
        }""",data)
        panel.get_by_role("button",name=msg["project.choose"],exact=True).click()
        panel.locator(".checks-tab").click()
        checks=panel.locator("[data-code-checks]")
        tab=checks.get_by_role("button",name=msg["publish.tab"],exact=True)
        tab.click()
        pageview=checks.locator("[data-publish]")
        pageview.locator("[data-build-preview]").click()
        start=pageview.locator("[data-build-start]")
        start.wait_for()
        assert page.evaluate("window.actions")==["status","plan"]
        start.click()
        receipt=pageview.locator("[data-build-receipt]")
        receipt.wait_for()
        assert data["package"]["expected"] in receipt.inner_text()
        page.screenshot(path=OUTPUT/f"build-{lang}.png")
        pageview.locator("[data-build-save]").click()
        pageview.get_by_text(msg["publish.saved"],exact=True).wait_for()
        pageview.get_by_role("button",name=msg["publish.lab"],exact=True).click()
        lab=pageview.locator("[data-delivery]")
        prepare=lab.locator("[data-lab-prepare]")
        confirm=lab.locator("[data-lab-confirm]")
        reconcile=lab.locator("[data-lab-reconcile]")
        request=lab.get_by_role("button",name=msg["publish.pull_request"],exact=True)
        assert request.is_disabled() and prepare.is_disabled()
        lab.locator("select").first.select_option("first")
        lab.locator('input[type="text"]').first.fill("review/esc")
        lab.get_by_role("checkbox").check()
        page.evaluate("window.bad=true")
        prepare.click()
        pageview.get_by_role("alert").wait_for()
        assert not confirm.count()
        page.evaluate("window.bad=false")
        prepare.click()
        confirm.wait_for()
        assert "local://mika/first" in lab.inner_text() and "src/escape.rs" in lab.inner_text()
        assert "confirm" not in page.evaluate("window.actions")
        confirm.scroll_into_view_if_needed()
        page.screenshot(path=OUTPUT/f"push-{lang}.png")
        confirm.click()
        reconcile.wait_for()
        assert not prepare.count() and not confirm.count()
        reconcile.click()
        request.click()
        choices=data["proposal"]["intent"]
        lab.get_by_label(msg["publish.title"]).fill(choices["title"])
        lab.get_by_label(msg["publish.body"]).fill(choices["body"])
        prepare.click()
        lab.locator("[data-lab-decline]").click()
        lab.get_by_text(msg["publish.declined"],exact=True).wait_for()
        prepare.click()
        confirm.wait_for()
        assert choices["title"] in lab.inner_text() and choices["body"] in lab.inner_text()
        confirm.scroll_into_view_if_needed()
        page.screenshot(path=OUTPUT/f"pr-{lang}.png")
        confirm.click()
        reconcile.wait_for()
        page.screenshot(path=OUTPUT/f"pr-unknown-{lang}.png")
        reconcile.click()
        lab.get_by_text(msg["publish.accepted"],exact=True).wait_for()
        actions=page.evaluate("window.actions")
        assert actions.count("confirm")==3 and actions.count("reconcile")==2 and actions.count("save")==1
        assert checks.evaluate("el=>el.scrollWidth<=el.clientWidth+1")
        page.evaluate("window.cut=true")
        checks.get_by_role("button",name=msg["code.proof"],exact=True).click()
        tab.click()
        pageview.get_by_text(msg["publish.unconfirmed"],exact=True).wait_for()
        assert not receipt.count() and not pageview.locator("[data-build-save]").count()
        panel.get_by_role("button",name=msg["project.close"],exact=True).click()
        page.close()
        assert not errors,errors
    print("RU and EN package, recipient, changed address, refusal, separate confirmations, lost replies and truncated output passed.")


if __name__=="__main__":
    main(exercise)
