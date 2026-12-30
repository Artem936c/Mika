"""Check local speech settings without a real microphone or online providers."""
from figure_check import OUTPUT, main


def check(browser, url):
    for lang, width in (("ru", 1080), ("en", 820)):
        page = browser.new_page(viewport={"width": width, "height": 750})
        page.set_default_timeout(15000)
        errors = []
        page.on("pageerror", lambda error: errors.append(str(error)))
        page.goto(url + "?mock=settings&page=voice&lang=" + lang)
        panel = page.locator(".conversation-settings")
        # Loading the complete dev module graph on a cold cache can overlap a Windows build.
        panel.wait_for(timeout=45000)
        panel.scroll_into_view_if_needed()
        assert panel.evaluate("e => e.scrollWidth <= e.clientWidth + 1")
        engine = panel.locator("select[data-recognizer]")
        assert engine.input_value() == "auto"
        engine.select_option("tinyasr")
        page.wait_for_function("() => document.querySelector('[data-recognizer]')?.value === 'tinyasr'")
        assert "TinyASR" in panel.locator("[data-engine-state]").inner_text()
        engine.select_option("vosk")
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
        assert not errors, errors
        page.close()
    print("Local dictionary and continuous voice settings passed in both languages.")


if __name__ == "__main__":
    main(check)
