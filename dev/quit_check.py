"""Check that the real close control is reachable and sends a native close, never a pin."""
from figure_check import main, OUTPUT


def check_quit(browser, url):
    for lang in ("ru", "en"):
        page = browser.new_page(viewport={"width": 1080, "height": 760}, reduced_motion="reduce")
        page.set_default_timeout(30000)
        errors = []
        page.on("pageerror", lambda exc: errors.append(str(exc)))
        label = "Закрыть Мику" if lang == "ru" else "Quit Mika"
        for surface, query, parent in [
            ("welcome", "home&window&welcome", ".wel"),
            ("home", "home&window", ".windowtools"),
            ("chat", "chat&window&lesson", ".cbar"),
            ("settings", "settings&window&page=permissions", ".app .page-title"),
            ("pinned", "chat&lesson", ".iw .cbar"),
            ("compact-settings", "settings&page=permissions", ".iw .page-title"),
        ]:
            page.set_viewport_size({"width": 1080, "height": 760})
            page.goto(f"{url}?mock={query}&lang={lang}", timeout=90000)
            button = page.locator(parent).get_by_role("button", name=label, exact=True)
            button.wait_for(timeout=90000)
            page.evaluate("""() => {
                const api = window.__TAURI_INTERNALS__, invoke = api.invoke.bind(api);
                window.closeCalls = [];
                api.invoke = (command, args) => {
                    if (command === 'plugin:window|close' || command === 'set_window_mode') {
                        window.closeCalls.push([command, args]);
                        return Promise.resolve();
                    }
                    return invoke(command, args);
                };
            }""")
            assert "Alt+F4" in button.get_attribute("title")
            sizes = [(1080,760), (620,460)] if "&window" in query else [(1080,760)]
            for width, height in sizes:
                page.set_viewport_size({"width":width, "height":height})
                button.click(trial=True)
                rect = button.bounding_box()
                assert rect["width"] >= 30 and rect["height"] >= 30
                if "&window" in query:
                    assert rect["x"] > width-90 and rect["y"] < 45, (surface, rect)
                assert button.evaluate("""b => {
                    const r=b.getBoundingClientRect();
                    return [[.2,.2],[.8,.2],[.5,.5],[.8,.8],[.2,.8]].every(([x,y]) =>
                        b.contains(document.elementFromPoint(r.left+r.width*x,r.top+r.height*y)));
                }"""), (lang, surface, rect)
                if surface == "home" and width == 620:
                    assert page.locator(".presence").evaluate("""b =>
                        b.getBoundingClientRect().right <= document.querySelector('.windowtools').getBoundingClientRect().left""")
                if "settings" in surface:
                    page.locator(parent).evaluate("h => h.parentElement.scrollTop = h.parentElement.scrollHeight")
                    button.click(trial=True)
                    assert button.bounding_box()["y"] < 85
                    page.locator(parent).evaluate("h => h.parentElement.scrollTop = 0")
                page.screenshot(path=OUTPUT / f"exit-{surface}-{lang}-{width}.png", animations="disabled")
            button.click()
            page.wait_for_function("window.closeCalls.length === 1")
            assert page.evaluate("window.closeCalls") == [["plugin:window|close", {"label":"island"}]], surface
            assert not errors, (surface, errors)
            print(lang, surface, "close control PASS", flush=True)
        page.close()


if __name__ == "__main__":
    main(check_quit)
