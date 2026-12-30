"""Check the reasoning selector through the same provider form the user sees."""
from figure_check import main, OUTPUT


def check_reasoning(browser, url):
    for language in ("ru", "en"):
        errors = []
        page = browser.new_page(viewport={"width": 1140, "height": 780}, reduced_motion="reduce")
        page.set_default_timeout(90000)
        page.on("pageerror", lambda e: errors.append(str(e)))
        page.goto(url + "?mock=settings&page=providers&reasoning&lang=" + language, timeout=90000)
        panel = page.locator("[data-reasoning]")
        effort = panel.locator("select[data-effort]")
        effort.wait_for()
        page.set_default_timeout(12000)
        form = page.locator(".form").filter(has=page.get_by_role("radio", name="Ollama", exact=True))
        model = form.locator(".mp > .row input").first
        address = form.locator("label input").first
        check = panel.locator("[data-check-reasoning]")
        page.evaluate("""() => {
            const api = window.__TAURI_INTERNALS__, original = api.invoke.bind(api);
            window.testCalls = [];
            api.invoke = async (cmd, data, ...rest) => {
                if (['model_reasoning','save_llm_settings','test_provider'].includes(cmd)) {
                    window.testCalls.push({cmd, effort:data?.reasoningEffort, network:data?.refresh});
                }
                if (cmd === 'model_reasoning' && data.model === 'slow') {
                    await new Promise(r => setTimeout(r, 850));
                    return {supported:true,api:'chat',levels:['minimal'],source:'catalog'};
                }
                return original(cmd, data, ...rest);
            };
        }""")
        assert model.input_value() == "gpt-6-luna"
        assert effort.evaluate("s=>Array.from(s.options,o=>o.value)") == [
            "", "none", "low", "medium", "high", "xhigh", "max"]
        assert effort.input_value() == ""
        effort.select_option("high")
        assert "Responses API" in panel.inner_text()
        assert panel.evaluate("e=>e.scrollWidth<=e.clientWidth+1")
        check_label = "Проверить" if language == "ru" else "Check"
        form.get_by_role("button", name=check_label, exact=True).click()
        page.wait_for_function("() => window.testCalls.some(c=>c.cmd==='test_provider')")
        assert page.evaluate("() => window.testCalls.find(c=>c.cmd==='test_provider').effort") == "high"
        assert not page.evaluate("() => window.testCalls.some(c=>c.cmd==='save_llm_settings')")
        form.get_by_role("button", name="Сохранить" if language == "ru" else "Save", exact=True).click()
        page.wait_for_function("() => window.testCalls.some(c=>c.cmd==='save_llm_settings')")
        assert page.evaluate("() => window.testCalls.find(c=>c.cmd==='save_llm_settings').effort") == "high"
        panel.screenshot(path=OUTPUT / f"reasoning-{language}.png")
        page.screenshot(path=OUTPUT / f"reasoning-page-{language}.png")

        # A slower result from another model must not re-enable stale controls.
        text_model = "gpt-4o-mini"
        model.fill("slow")
        page.wait_for_function("() => window.testCalls.some(c=>c.cmd==='model_reasoning')")
        model.fill(text_model)
        page.wait_for_timeout(1050)
        assert not effort.count()
        assert not page.evaluate("() => window.testCalls.some(c=>c.network)")
        model.fill("gpt-6.3-astra")
        effort.wait_for()
        assert not effort.locator('option[value="none"]').count()
        assert effort.input_value() == ""
        address.fill("https://example.test/v1")
        effort.wait_for(state="hidden")
        ollama_name = "Ollama"
        form.get_by_role("radio", name=ollama_name, exact=True).click()
        assert address.input_value() == "" and "localhost:11434" in address.get_attribute("placeholder")
        assert not model.input_value() and not effort.count()
        model.fill("local-model")
        check.click()
        effort.wait_for()
        assert effort.evaluate("s=>Array.from(s.options,o=>o.value)") == ["", "off", "on"]
        effort.select_option("on")
        form.get_by_role("radio", name="Anthropic", exact=True).click()
        assert address.input_value() == "" and "anthropic.com" in address.get_attribute("placeholder")
        assert not model.input_value() and not effort.count()
        model.fill("claude-test")
        check.click()
        page.wait_for_function("() => document.querySelector('option[value=high]') !== null")
        assert effort.evaluate("s=>Array.from(s.options,o=>o.value)") == ["", "low", "high"]
        assert effort.input_value() == ""
        assert not errors, errors
        page.close()
    print("RU/EN reasoning levels, save and probe, late results, unsupported model and endpoint changes passed")


if __name__ == "__main__":
    main(check_reasoning)
