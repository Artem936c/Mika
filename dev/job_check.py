"""Chat and Realtime Run widget against controlled, local IPC events."""
from figure_check import OUTPUT, main


def check(browser,url):
    for lang, mode in [("ru","partial"),("en","done")]:
        page=browser.new_page(viewport={"width":1050,"height":810})
        errors=[]
        page.set_default_timeout(9000)
        page.on("pageerror", lambda e:errors.append(str(e)))
        try:
            page.goto(url+"?mock=chat&window&runFixture="+mode+"&lang="+lang,timeout=50000)
            widget=page.locator('[data-job-widget].chat').first
            widget.wait_for(timeout=45000)
            assert widget.get_attribute("data-run")=="21"
            assert "47" in widget.inner_text() and "48" in widget.inner_text()
            def act(action):
                page.evaluate("x=>window.dispatchEvent(new CustomEvent('mika-job-test',{detail:x}))",action)
            act('gap')
            page.locator('[data-job-widget="unknown"]').first.wait_for()
            assert 'SECRET' not in widget.inner_text()
            act('complete')
            page.locator(f'[data-job-widget="{mode}"]').first.wait_for()
            act('late-error')
            page.wait_for_timeout(100)
            assert widget.get_attribute("data-job-widget")==mode
            if mode=="partial":
                assert "Ошибок 1" in widget.inner_text()
            widget.locator("[data-run-log]").click()
            widget.locator('[data-journal-id="21"] li').first.wait_for()
            assert 'SECRET' not in widget.locator('.attempt').inner_text()
            assert widget.locator('.attempt li').count()==4
            if mode=='partial':
                assert 'Частично готово' in widget.locator('.attempt li').first.inner_text()
            widget.screenshot(path=OUTPUT / f"run-{lang}.png",animations='disabled')
            act('call')
            page.locator('[data-job-widget="masked"]').first.wait_for()
            assert 'SECRET' not in widget.inner_text()
            assert 'SECRET' not in widget.evaluate("e=>e.outerHTML")
            assert not widget.locator("button").count()
            act('resume')
            page.locator(f'[data-job-widget="{mode}"]').first.wait_for()
            assert not errors, errors
            print("Job",lang,mode,"stale, disconnected, reconnected, journal and masked")
        finally:
            page.close()


if __name__=="__main__":
    main(check)
