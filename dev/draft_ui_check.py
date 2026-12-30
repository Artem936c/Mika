"""Use the real Svelte forms and Rust-exported WebPreview replies, without live IPC."""
import json
import os
from pathlib import Path
from figure_check import ROOT, OUTPUT, main


def open_page(browser, url, language, width, bundle, errors):
    page = browser.new_page(viewport={"width":width,"height":740}, reduced_motion="reduce")
    page.on("pageerror", lambda e: errors.append(str(e)))
    page.set_default_timeout(15000)
    page.goto(url + "?mock=settings&page=project&lang=" + language)
    panel = page.locator(".project-scope")
    panel.wait_for(timeout=70000)
    messages=json.loads((ROOT / f"frontend/src/locales/{language}.json").read_text(encoding="utf8"))
    page.evaluate("""bundle => {
        const api = window.__TAURI_INTERNALS__, invoke = api.invoke.bind(api);
        let active = null, preview = bundle.preview;
        window.draftRequests=[];
        api.invoke = async (cmd, data, ...args) => {
            if (cmd==='project_draft') {
                window.draftRequests.push(data.brief);
                active=data.key;
                return structuredClone(bundle.view);
            }
            if (cmd==='project_is_open') return active===data.key;
            if (cmd==='close_project') { active=null; return true; }
            if (cmd==='project_preview') {
                if (active!==data.key || data.request.root!==0) throw 'revoked';
                if (window.blockPreview) throw 'untrusted';
                if (window.stalePreview) return {...preview,epoch:preview.epoch+1};
                if (data.request.action==='filter') {
                    if (!data.request.approved || preview.version!==data.request.version ||
                        preview!==bundle.preview || !bundle.upgrade) throw 'changed';
                    preview=bundle.upgrade;
                }
                return structuredClone(preview);
            }
            if (cmd==='project_checks' && data.request.action==='resume') return bundle.view;
            if (cmd==='project_excerpt') return { text:bundle.preview.files[bundle.view.files[data.file].path], truncated:false };
            return invoke(cmd, data, ...args);
        };
    }""", bundle)
    return page, panel, messages


def upload(page, cards):
    page.evaluate("""async cards => {
        const canvas = document.createElement('canvas');
        canvas.width=cards?1440:360;
        canvas.height=cards?850:760;
        const c=canvas.getContext('2d');
        c.fillStyle=cards?'#f2f2f2':'#181818';
        c.fillRect(0,0,canvas.width,canvas.height);
        c.fillStyle=cards?'#c6c6c6':'#585858';
        if(cards) {
            for(let x=48;x<1400;x+=480) c.fillRect(x,292,375,524);
            c.fillStyle='#198776';
            c.fillRect(60,44,168,118);
        } else c.fillRect(16,268,328,465);
        const blob=await new Promise(resolve=>canvas.toBlob(resolve,'image/png'));
        const file=new File([blob],'local-private-name.png',{type:blob.type});
        const transfer=new DataTransfer();
        transfer.items.add(file);
        const input=document.querySelector('[data-code-brief] input[type=file]');
        input.files=transfer.files;
        input.dispatchEvent(new Event('change',{bubbles:true}));
    }""", cards)


def exercise(browser, url):
    base=Path(os.environ["MIKA_TEST_WEB_DRAFT"])
    errors=[]
    for lang,width in [("ru",760),("en",1060)]:
        cards=lang=="en"
        bundle=json.loads((base / (lang+".json")).read_text(encoding="utf8"))
        page,panel,msg=open_page(browser,url,lang,width,bundle,errors)
        create=panel.get_by_role("button",name=msg["draft.create"],exact=True)
        create.click()
        brief=panel.locator("[data-code-brief]")
        submit=brief.get_by_role("button",name=msg["draft.submit"])
        assert submit.is_disabled()
        brief.locator("input[type=file]").set_input_files({
            "name":"wrong.png","mimeType":"image/png","buffer":b"<script>bad()</script>"
        })
        brief.get_by_role("alert").wait_for()
        assert submit.is_disabled()
        brief.get_by_role("button",name=msg["draft.remove"]).click()
        upload(page,cards)
        role=brief.get_by_role("status")
        role.get_by_text("1440" if cards else "360",exact=False).wait_for()
        assert msg["draft.cards" if cards else "draft.rows"] in role.inner_text()
        assert submit.is_enabled()
        brief.locator("input[type=text]").fill(bundle["preview"]["spec"]["title"])
        brief.locator("textarea").fill("Show checks as cards, with a logo" if cards else
                                       "Тёмная таблица запусков с фильтром ошибок")
        assert submit.evaluate("el=>el.getBoundingClientRect().bottom<=el.closest('.page').getBoundingClientRect().bottom+1")
        page.screenshot(path=OUTPUT / f"brief-{lang}.png")
        submit.click()
        active=panel.locator("[data-code-draft]")
        frame=active.locator('iframe')
        frame.wait_for()
        assert frame.get_attribute("sandbox")=="allow-scripts"
        interior=active.frame_locator("iframe")
        interior.locator("#rows li").first.wait_for()
        assert interior.locator("#rows li").count()==48
        payload=page.evaluate("window.draftRequests")
        assert len(payload)==1 and payload[0]["locale"]==lang
        assert "local-private-name" not in json.dumps(payload)
        assert set(payload[0]["sketch"])=={"width","height","columns","dark","rgb","graphic"}
        assert payload[0]["sketch"]["graphic"]==cards
        assert payload[0]["sketch"]["columns"]==(3 if cards else 1)
        assert active.evaluate("el=>el.scrollWidth<=el.clientWidth+1")
        if cards:
            assert interior.locator("#filters").is_hidden()
            active.get_by_role("button",name=msg["draft.add"]).press("Enter")
            active.locator("small[role=status]").wait_for()
            assert "results.js" in active.locator("small[role=status]").inner_text()
        interior.locator("#errors").press("Space")
        assert interior.locator("#rows li").count()==1
        interior.locator("#view").select_option("after")
        assert interior.locator("#rows li").count()==0
        active.get_by_role("checkbox").check()
        assert frame.bounding_box()["width"]<=360
        page.screenshot(path=OUTPUT / f"draft-{lang}-empty.png")
        assert interior.locator("#empty").evaluate("el=>el.offsetWidth && el.getBoundingClientRect().top>=-1 && el.getBoundingClientRect().bottom<=innerHeight+1")
        assert interior.locator("#errors").evaluate("el=>el.scrollWidth<=el.clientWidth && el.offsetHeight<=32")
        active.get_by_role("button",name=msg["draft.notes"]).click()
        assert msg["draft.assume_empty"] in active.inner_text()
        assert msg["draft.assume_approximate"] in active.inner_text()
        active.get_by_role("button",name=msg["draft.files"]).click()
        active.locator("select").select_option("results.js")
        assert "ENABLE_FILTER = true" in active.locator("pre").inner_text()
        active.locator("select").select_option("README.md")
        assert "node checks.cjs --require-filter" in active.locator("pre").inner_text()
        panel.get_by_role("button",name=msg["project.files"],exact=False).first.click()
        panel.locator("pre").wait_for()
        page.evaluate("window.blockPreview=true")
        panel.locator(".tabs").get_by_role("button",name=msg["draft.tab"]).click()
        active.get_by_role("alert").wait_for()
        assert frame.count()==0
        panel.get_by_role("button",name=msg["project.close"]).click()
        create.wait_for()
        page.evaluate("window.blockPreview=false;window.stalePreview=true")
        create.click()
        brief.locator("textarea").fill("Table")
        submit.click()
        create.wait_for()
        assert frame.count()==0
        assert page.evaluate("window.draftRequests.length")==2
        page.close()
    assert not errors, errors
    print("RU/EN sketches, private metadata, sandboxed generated panels, filter upgrade, source and stale preview gates passed.")


if __name__=="__main__":
    main(exercise)
