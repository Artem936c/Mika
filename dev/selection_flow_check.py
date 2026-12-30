"""Interactive shortening in the local UI fixture. No external windows are used."""
from figure_check import main, OUTPUT


def check(browser, url):
    for lang, width, height, extra in [
        ("ru", 1410, 900, ""), ("en", 1040, 730, "&changed"),
        ("ru", 760, 620, "&loss"), ("en", 600, 480, ""),
    ]:
        page = browser.new_page(viewport={"width": width, "height": height}, reduced_motion="reduce")
        errors = []
        page.on("pageerror", lambda exc: errors.append(str(exc)))
        page.set_default_timeout(16000)

        def el(key):
            return page.locator(f"[data-{key}]").first

        def click(key):
            el(key).click()

        def selected(ident, text):
            page.evaluate("""([id,text]) => window.__TAURI_INTERNALS__.invoke('plugin:event|emit',{
              event:'mika://ui',payload:{action:'selection',id,text,app:'Fixture.exe'}
            })""", [ident, text])
            el("selection-original").wait_for()
            assert el("selection-original").inner_text() == text
            assert not el("selection-suggestion").count()
            assert not el("selection-replace").count()

        def shot(label):
            for key in ("scroll", "selection-command"):
                assert el(key).evaluate("e=>e.scrollWidth<=e.clientWidth+2"), key
            page.screenshot(path=OUTPUT / f"selection-flow-{label}-{width}.png", animations="disabled")

        try:
            page.goto(f"{url}?mock=home&window&lang={lang}&runFixture=partial{extra}", timeout=90000)
            page.locator("[data-home] canvas[data-ready=yes]").first.wait_for(timeout=90000)
            page.evaluate("""()=>{
              const native=window.__TAURI_INTERNALS__, old=native.invoke.bind(native);
              window.selectionCalls=[];
              native.invoke=(cmd,args,...rest)=>{
                if(['selection_action','selection_paste'].includes(cmd))
                  window.selectionCalls.push([cmd,structuredClone(args)]);
                return old(cmd,args,...rest);
              };
            }""")
            click("nav=commands")
            click('scheme-template="shorten"')
            click("scheme-save")
            el('scheme-version="1"').wait_for()
            click("scheme-run")
            el("selection-wait").get_by_text("Ctrl+Alt+X").wait_for()
            selected("81", "В данный момент времени сумма 12 345 ₽.")
            assert not page.evaluate("window.selectionCalls")
            click("selection-local")
            el("selection-replace").wait_for()
            assert el("selection-suggestion").inner_text() == "Сейчас сумма 12 345 ₽."
            assert el("selection-original").locator("del").inner_text()
            assert el("selection-suggestion").locator("ins").inner_text()
            shot("compare")
            assert page.evaluate("window.selectionCalls") == [
                ["selection_action", {"id": "81", "action": "compact_local", "version": {"id": 1, "revision": 1}}]
            ]
            selected("82", "На данный момент сумма 12 345 ₽.")
            if extra == "&loss":
                click("selection-model")
                el("selection-changed").wait_for()
                assert not el("selection-replace").count()
            click("selection-local")
            click("selection-replace")
            el("selection-error" if extra == "&changed" else "selection-verified").wait_for()
            assert not el("selection-replace").count()
            calls = page.evaluate("window.selectionCalls.filter(([k])=>k==='selection_paste')")
            assert len(calls) == 1 and calls[0][1]["id"] == "82"
            assert set(calls[0][1]) == {"id", "preview"}
            assert page.evaluate("""args=>window.__TAURI_INTERNALS__.invoke('selection_paste',args)
                                 .then(()=>false,()=>true)""", calls[0][1])
            click("run-close")
            click("scheme-node=s2")
            click("scheme-remove")
            el("scheme-port=next").select_option("end")
            click("scheme-save")
            el('scheme-version="2"').wait_for()
            click("scheme-run")
            el("selection-command").wait_for()
            selected("83", "В настоящее время сумма 12 345 ₽.")
            click("selection-local")
            el("selection-readonly").wait_for()
            assert not el("selection-replace").count()
            assert page.evaluate("""()=>window.__TAURI_INTERNALS__.invoke('selection_action',{
              id:'83',action:'compact_local',version:{id:1,revision:1}}).then(()=>false,()=>true)""")
            saved = page.evaluate("""()=>window.__TAURI_INTERNALS__.invoke('flow_library',{
                request:{action:'read',version:{id:1,revision:2}}})""")
            assert "12 345" not in str(saved) and "Fixture" not in str(saved)
            page.evaluate("()=>window.dispatchEvent(new CustomEvent('mika-job-test',{detail:'call'}))")
            el("selection-command").wait_for(state="detached")
            assert "12 345" not in page.locator("body").inner_text()
            assert not errors, errors
            print("Selection route, review, one paste, read-only version and call passed", lang, width)
        except Exception:
            print("Errors", errors[:2], page.locator("main").first.inner_text()[-410:])
            page.screenshot(path=OUTPUT / f"selection-flow-problem-{width}.png", animations="disabled")
            raise
        finally:
            page.close()


if __name__ == "__main__":
    main(check)
