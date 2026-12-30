"""Check the actual Ogg sample and draft controls. All Telegram data are fixtures."""
from figure_check import OUTPUT, main


def check(browser, url):
    for lang, width, height, mode in [
        ("ru", 390, 710, ""), ("en", 590, 720, ""), ("ru", 1000, 600, ""),
        ("ru", 620, 460, "window"), ("en", 780, 560, "window")
    ]:
        page = browser.new_page(viewport={"width": width, "height": height})
        errors = []
        page.on("pageerror", lambda e: errors.append(str(e)))
        page.set_default_timeout(15000)
        try:
            page.goto(f"{url}?mock=chat&{mode}&note&lang={lang}")
            ru = lang == "ru"
            card = page.get_by_role("region", name="Голосовое · Черновик" if ru else "Voice note · Draft")
            card.wait_for(timeout=45000)
            assert "Алексей Новиков" in card.inner_text()
            page.wait_for_function("""() => {
                const {left, right} = document.querySelector('.cbar').getBoundingClientRect();
                return left >= 0 && right <= innerWidth;
            }""")
            for selector in (".cbar", ".note", ".wx"):
                for elem in page.locator(selector).all():
                    assert elem.evaluate("(e) => e.scrollWidth <= e.clientWidth + 1"), selector
            card.locator("button.play").click()
            page.wait_for_function("Number(document.querySelector('.note input[type=range]')?.value) > 100")
            card.locator("button.play").click()
            seek = card.get_by_role("slider")
            for key in ("End", "Home", "PageUp"):
                seek.press(key)
            page.screenshot(path=OUTPUT / f"voice-note-{lang}-{width}.png", animations="disabled")
            card.get_by_role("button", name="Изменить текст" if ru else "Edit text").click()
            phrase = "Привет, я Мика и меня сильно прокачали!"
            card.get_by_role("textbox").fill(phrase)
            card.get_by_role("button", name="Перезаписать" if ru else "Record again").click()
            card.get_by_text(phrase, exact=True).wait_for()
            card.get_by_role("button", name="Удалить черновик" if ru else "Discard draft").click()
            card.wait_for(state="detached")
            assert not errors, errors
            print(lang, width, "local preview, seek, edit and discard passed")
        finally:
            page.close()


if __name__ == "__main__":
    main(check)
