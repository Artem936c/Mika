"""Headless exercise of the teaching window. Only a mocked webview sees Escape."""
from figure_check import main, OUTPUT


def check_lab(browser, url):
    errors = []
    for width, height in ((860, 590), (560, 480)):
        page = browser.new_page(viewport={"width": width, "height": height}, reduced_motion="reduce")
        page.set_default_timeout(4500)
        page.on("pageerror", lambda e: errors.append(str(e)))
        route = url + "?mock=control-lab&view=control-lab"
        page.goto(route)
        run = page.get_by_role("button", name="Пролистай список", exact=True)
        run.wait_for()
        assert page.locator(".person", has_text="Алексей Новиков").count() == 2
        assert page.locator("main").evaluate("m=>m.scrollWidth<=m.clientWidth+1 && m.scrollHeight<=m.clientHeight+1")
        page.screenshot(path=OUTPUT / f"lab-start-{width}.png")
        run.click()
        page.wait_for_function("Number(document.querySelector('output').innerText)>=3")
        page.screenshot(path=OUTPUT / f"lab-scroll-{width}.png")
        page.keyboard.press("Escape")
        page.keyboard.press("Escape")
        page.locator('[data-phase="waiting"]').wait_for()
        value = page.locator("output").inner_text()
        page.locator('[data-phase="passed"]').wait_for()
        assert page.locator("output").inner_text() == value
        assert page.locator(".proof .ok").count() == 3
        page.screenshot(path=OUTPUT / f"lab-done-{width}.png")
        page.get_by_role("checkbox").check()
        page.get_by_role("button", name="Повторить проверку").click()
        page.wait_for_function("Number(document.querySelector('output').innerText)>=1")
        page.keyboard.press("F2")
        page.locator('[data-phase="paused"]').wait_for()
        page.get_by_role("button", name="Продолжить", exact=True).click()
        page.locator('[data-phase="scrolling"]').wait_for()
        page.get_by_role("button", name="Остановить", exact=True).click()
        page.locator('[data-phase="cancelled"]').wait_for()
        assert not page.locator('[data-phase="passed"]').count()
        page.goto(route + "&unavailable")
        run.click()
        page.get_by_role("alert").wait_for()
        assert run.is_enabled()
        page.close()
    page = browser.new_page(viewport={"width": 560, "height": 480}, reduced_motion="reduce")
    page.on("pageerror", lambda e: errors.append(str(e)))
    page.set_default_timeout(4500)
    page.goto(url + "?mock=control-lab&view=control-lab&lang=en")
    page.get_by_role("button", name="Scroll the list").wait_for()
    assert page.locator(".person", has_text="Alexey Novikov").count() == 2
    assert page.locator(".person", has_text="Алексей Новиков").count() == 0
    assert page.locator("main").evaluate("m=>m.scrollWidth<=m.clientWidth+1 && m.scrollHeight<=m.clientHeight+1")
    page.goto(url + "?mock=settings&page=tools")
    # Loading Settings also compiles the main app on a cold Vite server.
    launcher = page.get_by_role("button", name="Проверить двойной Esc")
    launcher.wait_for(timeout=90000)
    page.evaluate("document.fonts.ready.then(() => true)")
    with page.expect_popup() as opened:
        launcher.click()
    child = opened.value
    child.get_by_role("button", name="Пролистай список").wait_for()
    child.close()
    page.close()
    assert not errors, errors
    print("Control lab states, two layouts, pause, delayed reply and cancellation passed")


if __name__ == "__main__":
    main(check_lab)
