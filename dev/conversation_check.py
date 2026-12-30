"""Check local speech settings without a real microphone or online providers."""
from figure_check import OUTPUT, main


def check(browser, url):
    for lang, width in (("ru", 1080), ("en", 820)):
        page = browser.new_page(viewport={"width": width, "height": 750})
        page.set_default_timeout(90000)
        errors = []
        page.on("pageerror", lambda error: errors.append(str(error)))
        page.goto(url + "?mock=settings&page=voice&lang=" + lang)
        panel = page.locator(".conversation-settings")
        # Loading the complete dev module graph on a cold cache can overlap a Windows build.
        panel.wait_for()
        page.set_default_timeout(15000)
        panel.scroll_into_view_if_needed()
        assert panel.evaluate("e => e.scrollWidth <= e.clientWidth + 1")
        engine = panel.locator("select[data-recognizer]")
        assert engine.input_value() == "auto"
        page.evaluate("""() => {
            const bridge = window.__TAURI_INTERNALS__, invoke = bridge.invoke.bind(bridge);
            window.speechCalls = [];
            bridge.invoke = async (cmd, args, ...rest) => {
                if (['set_conversation','save_speech_settings','test_microphone'].includes(cmd))
                    window.speechCalls.push([cmd, args]);
                return invoke(cmd, args, ...rest);
            };
        }""")
        engine.select_option("tinyasr")
        language = panel.locator("[data-tiny-language]")
        language.wait_for()
        assert language.input_value() == "ru"
        assert language.evaluate("e => Array.from(e.options, v => v.value)") == ["ru", "en", "uk"]
        assert "TinyASR" in panel.locator("[data-engine-state]").inner_text()
        assert page.evaluate("speechCalls[0][1].tinyAsr && speechCalls[0][1].localRecognition")
        assert panel.locator("[data-mic-test]").is_enabled()
        engine.evaluate("e=>e.scrollIntoView({block:'center',behavior:'instant'})")
        region = engine.evaluate("""e => {
            const start = e.closest('label').getBoundingClientRect();
            const end = document.querySelector('.tiny-controls').getBoundingClientRect();
            return {x:start.x-8, y:start.y-10, width:start.width+16, height:end.bottom-start.y+22};
        }""")
        page.screenshot(path=OUTPUT / f"tinyasr-{lang}.png", clip=region)
        language.select_option("uk")
        page.wait_for_function("speechCalls.some(([cmd,a])=>cmd==='set_conversation' && a.tinyLanguage==='uk')")
        panel.locator("[data-mic-test]").click()
        panel.locator(".heard").wait_for()
        assert not page.evaluate("speechCalls.some(([cmd])=>cmd==='save_speech_settings')")
        engine.select_option("vosk")
        language.wait_for(state="detached")
        assert "Vosk" in panel.locator("[data-engine-state]").inner_text()
        heard, written = panel.locator("input[type=text]").all()
        add = panel.locator("button[data-save]")
        assert add.is_disabled()
        heard.fill("Никитина")
        written.fill("Новикова")
        add.click()
        row = panel.locator("li", has_text="Никитина")
        row.wait_for()
        assert "Новикова" in row.inner_text()
        panel.screenshot(path=OUTPUT / f"conversation-{lang}.png")
        row.get_by_role("button").click()
        row.wait_for(state="detached")
        # An incomplete install must keep the explicit offline choice, even with a cloud model set.
        page.goto(url + "?mock=settings&page=voice&missingTiny&lang=" + lang)
        engine.select_option("tinyasr")
        panel.locator("[data-engine-state].warn").wait_for()
        assert engine.input_value() == "tinyasr"
        assert panel.locator("[data-mic-test]").is_disabled()
        assert "TinyASR" in panel.locator("[data-engine-state]").inner_text()
        assert not errors, errors
        page.close()
    print("TinyASR selection, language, missing kit, microphone controls and dictionary passed in both languages.")


if __name__ == "__main__":
    main(check)
