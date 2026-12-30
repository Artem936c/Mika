"""The lesson UI uses synthetic levels. Never opens a microphone."""
from figure_check import OUTPUT, main


def check(browser, url):
    for lang, width, height, extra in [
        ("ru", 390, 705, ""), ("en", 630, 650, "&quiet&flat"),
        ("ru", 700, 465, "&window"), ("en", 920, 600, "&window&quiet")
    ]:
        page = browser.new_page(viewport={"width": width, "height": height})
        page.set_default_timeout(9000)
        errors = []
        page.on("pageerror", lambda error: errors.append(str(error)))
        try:
            page.goto(url + f"?mock=chat&lesson&lang={lang}{extra}")
            card = page.locator("[data-mic-lesson]")
            card.wait_for(timeout=45000)
            assert card.evaluate("e => e.scrollWidth <= e.clientWidth + 1")
            assert card.get_attribute("data-mic-lesson") == "point"
            assert card.locator("[data-on-call]").is_visible() == ("quiet" in extra)
            page.screenshot(path=OUTPUT / f"lesson-{width}.png")
            select = card.locator("select")
            if width == 390:
                card.locator("[data-mic-target]").click()
            else:
                select.select_option(label="USB Audio")
            page.locator('[data-mic-lesson="ready"]').wait_for()
            card.locator("button[data-next]").click()
            page.locator('[data-mic-lesson="measure"]').wait_for()
            finish = "no_signal" if "flat" in extra else "verified"
            page.locator(f'[data-mic-lesson="{finish}"]').wait_for()
            assert card.locator("[data-level]").count() >= 10
            assert card.evaluate("e => e.scrollWidth <= e.clientWidth + 1")
            page.screenshot(path=OUTPUT / f"lesson-finish-{width}.png")
            card.locator("button[data-dismiss]").click()
            card.wait_for(state="detached")
            assert not errors, errors
            print(lang, width, finish, "passed")
        finally:
            page.close()
    page = browser.new_page(viewport={"width": 960, "height": 750})
    page.set_default_timeout(10000)
    try:
        page.goto(url + "?mock=settings&page=voice&lang=ru&remembered")
        panel = page.locator("[data-speech-profile]")
        panel.wait_for(timeout=45000)
        assert "USB Audio" in panel.inner_text() and "Голос" in panel.inner_text()
        panel.locator("[data-forget]").click()
        panel.locator("[data-forget]").wait_for(state="detached")
        panel.locator("[data-quiet]").click()
        page.locator('[data-quiet][aria-pressed="true"]').wait_for()
        panel.screenshot(path=OUTPUT / "lesson-profile.png")
        panel.locator("[data-explain]").click()
        page.locator("[data-mic-lesson]").wait_for()
        print("preference, call profile and lesson from settings passed")
    finally:
        page.close()


if __name__ == "__main__":
    main(check)
