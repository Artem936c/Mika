"""Provider settings through the UI, with only IPC requests replaced by a test double."""
from figure_check import main, OUTPUT


MOCK = """() => {
    const api = window.__TAURI_INTERNALS__, invoke = api.invoke.bind(api);
    window.calls = [];
    window.failSave = false;
    window.failMedia = false;
    api.invoke = async (cmd, data, ...rest) => {
        if (['save_llm_settings', 'save_media_providers', 'test_provider', 'list_models'].includes(cmd)) {
            calls.push({cmd, model:data?.model, base:data?.baseUrl,
                draft:data?.apiKey === 'synthetic-key', effort:data?.reasoningEffort});
        }
        if (cmd === 'save_llm_settings' && failSave) throw new Error('test write failure');
        if (cmd === 'save_media_providers') {
            if (window.failMedia) throw new Error('test media failure');
            return null;
        }
        if (cmd === 'provider_has_key') {
            if (data.baseUrl.includes('slow-key.test')) await new Promise(r => window.finishLookup = r);
            return data.baseUrl.includes('slow-key.test') || data.baseUrl.includes('saved.test');
        }
        if (cmd === 'test_provider') {
            if (!data?.model || data.model === 'bad') throw new Error('test connection failure');
            if (data.model === 'slow') await new Promise(resolve => window.finishProbe = resolve);
            return 420;
        }
        if (cmd === 'list_models') {
            const id = data.baseUrl.includes('old.test') ? 'old-result' : 'new-result';
            if (id === 'old-result') await new Promise(resolve => window.finishCatalog = resolve);
            return {filtered:true, currency:'$', models:[{id, name:id, description:'test',
                inputs:['text'], outputs:['text'], context:4096, tools:true, prices:[]}]};
        }
        return invoke(cmd, data, ...rest);
    };
}"""


def check_setup(browser, url):
    issues = []

    def check(result, label):
        if not result:
            issues.append(f"{lang} {label}")

    for lang in ("ru", "en"):
        page = browser.new_page(viewport={"width": 620, "height": 460}, reduced_motion="reduce")
        page.on("pageerror", lambda e: issues.append(str(e)))
        page.set_default_timeout(25000)
        page.goto(f"{url}?mock=home&window&welcome&reasoning&lang={lang}", timeout=90000)
        page.locator(".wel summary").wait_for(timeout=120000)
        page.locator(".wel summary").click()
        form = page.locator(".wel .form").first
        field = form.locator(".mp input").first
        service = form.locator("label input").first
        secret = form.locator("[type=password]")
        browse = form.locator(".mp .row button").first
        probe = form.get_by_role("button", name="Проверить" if lang == "ru" else "Check", exact=True)
        next_step = page.locator(".wel .nav .pri")
        page.locator("[data-effort]").wait_for()
        page.evaluate(MOCK)

        await_model = "window.calls.filter(c => c.cmd==='list_models')"
        saves = "window.calls.filter(c => c.cmd==='save_llm_settings')"
        extra = page.locator(".wel button.more")
        image_form = page.locator(".wel .form").nth(1)
        vision = image_form.locator(".mp input").first
        check(not image_form.is_visible(), "secondary form pushes continuation out of the way")
        extra.click()
        vision.fill("vision-sample")
        extra.click()
        check(not image_form.is_visible(), "secondary section did not collapse")
        extra.click()
        check(vision.input_value() == "vision-sample", "collapsing vision discarded changes")
        extra.click()
        field.fill("bad")
        secret.fill("synthetic-key")
        probe.click()
        form.locator(".status.bad").wait_for()
        page.screenshot(path=OUTPUT / f"probe-failed-{lang}.png")
        check(not page.evaluate(saves), "checking a broken endpoint saved it")
        check(secret.input_value() == "synthetic-key", "probe discarded the draft key")
        check(page.evaluate("calls.some(c => c.cmd==='test_provider' && c.draft && c.model==='bad')"),
              "probe did not use the draft settings")
        check("synthetic-key" not in form.inner_text(), "key shown in status text")
        page.evaluate("calls.length = 0")

        service.fill("https://slow-key.test/v1")
        page.wait_for_function("!!window.finishLookup")
        service.fill("http://localhost:1234/v1")
        page.evaluate("finishLookup()")
        page.wait_for_timeout(220)
        check(not form.locator(".bt.no").count() and not page.locator(".prov .lat.warn").count(),
              "local server asks for a key or shows a stale delete button")
        service.fill("https://saved.test/v1")
        page.wait_for_function("!document.querySelector('.prov .lat.warn')")
        check(not secret.input_value() and not form.locator(".bt.no").count(),
              "another service showed a key or enabled deletion")
        service.fill("https://old.test/v1")
        secret.fill("synthetic-key")
        browse.click()
        page.wait_for_function("!!window.finishCatalog")
        check(page.evaluate(await_model)[0]["draft"], "model list ignored the draft key")
        service.fill("https://new.test/v1")
        check(not secret.input_value(), "old address kept the typed key")
        check(not form.locator(".mp .panel").count(), "old catalogue still open")
        if form.locator(".mp .panel").count():
            browse.click()
        browse.click()
        page.get_by_text("new-result", exact=True).first.wait_for()
        page.evaluate("finishCatalog()")
        page.wait_for_timeout(200)
        check("new-result" in form.inner_text() and "old-result" not in form.inner_text(),
              "late catalogue replaced the new provider")
        browse.click()
        field.fill("slow")
        probe.click()
        page.wait_for_function("!!window.finishProbe || !!document.querySelector('.form .status.bad')")
        if page.evaluate("!!window.finishProbe"):
            check(probe.is_disabled(), "duplicate request allowed")
            field.fill("other")
            page.evaluate("finishProbe()")
            page.wait_for_timeout(260)
            check(not page.locator(".prov .lat.ok").count(), "old latency shown for edited model")
        else:
            check(False, "probe did not use new model")

        page.evaluate("calls.length=0; window.failSave=true")
        field.fill("example-model")
        secret.fill("synthetic-key")
        check("сохран" in next_step.inner_text().lower() if lang == "ru" else "save" in next_step.inner_text().lower(),
              "continue does not describe saving")
        next_step.scroll_into_view_if_needed()
        page.screenshot(path=OUTPUT / f"setup-next-{lang}.png")
        next_step.click()
        page.wait_for_function("!!document.querySelector('.form .status.bad,.wel .stack')")
        if page.locator(".wel .stack").count():
            check(False, "lost the draft on next without saving")
        else:
            check(field.input_value() == "example-model" and bool(secret.input_value()), "failed save lost draft")
            check(form.locator(".status.bad").evaluate("""e => {
                const r=e.getBoundingClientRect();
                return r.top>35 && r.bottom<=innerHeight && e.contains(document.elementFromPoint(r.x+4,r.y+r.height/2))
            }"""), "failed save message is offscreen")
            check(next_step.evaluate("e=>e.getBoundingClientRect().bottom<=innerHeight"), "retry button cropped")
            page.screenshot(path=OUTPUT / f"setup-error-{lang}.png")
            page.evaluate("window.failSave=false; window.failMedia=true; calls.length=0")
            next_step.click()
            image_form.locator(".status.bad").wait_for()
            check(vision.input_value() == "vision-sample", "failed secondary save discarded changes")
            check(image_form.locator(".status.bad").evaluate("""e => {
                const r=e.getBoundingClientRect();
                return r.top>35 && r.bottom<=innerHeight && e.contains(document.elementFromPoint(r.x+4,r.y+r.height/2));
            }"""), "secondary save error is offscreen")
            check(next_step.evaluate("e=>e.getBoundingClientRect().bottom<=innerHeight"), "secondary retry cropped")
            page.screenshot(path=OUTPUT / f"setup-media-{lang}.png")
            page.evaluate("window.failMedia=false")
            next_step.click()
            page.locator(".wel .stack").wait_for()
            check(page.evaluate("calls.filter(c=>c.cmd==='save_media_providers').length") == 2,
                  "secondary form did not retry exactly once")
            check(len(page.evaluate(saves)) == 1 and page.evaluate(saves)[0]["draft"], "save was not executed exactly once")
            page.locator(".wel .nav .bt:not(.pri)").click()
            page.locator(".wel summary").click()
            page.wait_for_function("document.querySelector('.wel .form .mp input')?.value==='example-model'")
            check(not secret.input_value(), "persisted secret returned to UI")
            next_step.click()
            page.locator(".wel .stack").wait_for()
            check(len(page.evaluate(saves)) == 1, "re-saved an untouched draft")
        page.close()
    assert not issues, "\n" + "\n".join(issues)
    print("RU and EN: private draft, failed probe, stale results, explicit continuation and retry passed")


if __name__ == "__main__":
    main(check_setup)
