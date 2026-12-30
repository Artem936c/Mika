"""Exercise local-only chat trust, one-shot send and revocation with a mock bridge."""
from figure_check import main, OUTPUT


def check_permissions(browser, url):
    errors = []
    for lang in ("ru", "en"):
        ru = lang == "ru"
        page = browser.new_page(viewport={"width": 1080, "height": 760}, reduced_motion="reduce")
        page.set_default_timeout(15000)
        page.on("pageerror", lambda error: errors.append(str(error)))
        for mock in ("trustaccess", "sendaccess"):
            trust = mock == "trustaccess"
            for compact in (False, True):
                page.goto(url + f"?mock={mock}&lang={lang}" + ("&inchat" if compact else ""))
                card = page.locator(".cf")
                card.wait_for(timeout=90000)
                page.evaluate("""() => {
                    const api = window.__TAURI_INTERNALS__, invoke = api.invoke.bind(api);
                    window.answers = [];
                    api.invoke = (cmd, args) => {
                        if (cmd === 'answer_confirm') window.answers.push(args.answer);
                        return invoke(cmd, args);
                    };
                }""")
                buttons = card.get_by_role("button")
                buttons.last.click(trial=True)
                label = f"{mock}-{lang}-" + ("chat" if compact else "island")
                card.screenshot(path=OUTPUT / f"{label}.png", animations="disabled")
                assert buttons.count() == (3 if trust else 2), label
                for el in (card, card.locator(".why"), card.locator("pre"), card.locator(".acts")):
                    assert el.evaluate("""e => e.scrollHeight <= e.clientHeight + 1 &&
                        e.scrollWidth <= e.clientWidth + 1"""), (label, el, el.evaluate(
                            "e => [e.scrollHeight, e.clientHeight,e.scrollWidth,e.clientWidth]"))
                if trust:
                    assert "model.test" in card.inner_text() and "voice.test" in card.inner_text()
                    card.get_by_role("button", name="Доверять" if ru else "Trust services").wait_for()
                    card.get_by_role("button", name="Только этот чат" if ru else "This chat only").wait_for()
                    expected = "once" if compact else "always"
                    buttons.nth(1 if compact else 0).click()
                else:
                    assert "Анна Орлова" in card.inner_text() and "Telegram.exe" in card.inner_text()
                    card.get_by_role("button", name="Отправить один раз" if ru else "Send once").wait_for()
                    expected = "deny" if compact else "once"
                    buttons.nth(1 if compact else 0).click()
                card.wait_for(state="detached")
                assert page.evaluate("window.answers") == [expected]
        page.goto(url + f"?mock=settings&page=permissions&lang={lang}&trusted")
        mode = page.locator("[data-prompt-mode]")
        saved = page.locator("[data-trusted]")
        saved.wait_for(timeout=90000)
        assert "model.test" in saved.inner_text() and "voice.test" in saved.inner_text()
        page.screenshot(path=OUTPUT / f"permissions-{lang}.png", animations="disabled")
        page.get_by_role("button", name="Забыть доверие" if ru else "Forget trust").click()
        saved.wait_for(state="detached")
        page.get_by_role("button", name="Запретить передачу" if ru else "Block transfers").click()
        each = mode.get_by_role("button", name="По шагам" if ru else "Step by step")
        each.click()
        page.locator('[data-prompt-mode] button:nth-child(2)[aria-pressed="true"]').wait_for()
        assert not saved.count()
        page.get_by_role("button", name="Снова спрашивать" if ru else "Ask again").wait_for()
        mode.get_by_role("button", name="Меньше вопросов" if ru else "Fewer prompts").click()
        page.locator('[data-prompt-mode] button:first-child[aria-pressed="true"]').wait_for()
        assert not errors, errors
        page.close()
    print("Trust, revocation, strict mode, single send and both window sizes passed in RU/EN.")


if __name__ == "__main__":
    main(check_permissions)
