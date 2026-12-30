"""Exercise the actual drag + zoom Svelte picker, independent of native UIA."""
from figure_check import OUTPUT, main


def check(browser, url):
    demo = browser.new_page(viewport={"width": 850, "height": 700})
    demo.goto(url + "src/dev/widget-source.html")
    assert demo.get_by_role("progressbar", name="Экспорт").count() == 1
    demo.locator("#advance").click()
    assert demo.locator("#first").evaluate("e => e.value") == 48
    demo.locator("#swap").click()
    assert demo.locator("progress").first.get_attribute("id") == "second"
    demo.locator("#hundred").click()
    assert demo.locator("#first").evaluate("e => e.value") == 100
    demo.locator("#error").click()
    assert "ошибка" in demo.locator("#status").inner_text()
    demo.locator("#duplicate").click()
    assert demo.get_by_role("progressbar", name="Экспорт").count() == 2
    demo.locator("#another").click()
    assert "Другой" in demo.title()
    demo.close()
    print("Passed the local two-indicator fixture")
    for scale, lang in ((1, "ru"), (1.5, "en"), (2, "ru")):
        w, h = int(900/scale), int(450/scale)
        page = browser.new_page(viewport={"width": w, "height": h}, device_scale_factor=scale)
        errors = []
        page.set_default_timeout(12000)
        page.on("pageerror", lambda e: errors.append(str(e)))
        page.add_init_script("""window.testBoxes = []; window.addEventListener("mock-fragment",
          event => window.testBoxes.push(event.detail));""")
        try:
            view = f"{url}?view=target&mock=grid&grid=1&mode=fragment&lang={lang}"
            page.goto(view, timeout=50000)
            ready = page.locator('.picker[data-guide="painted"]')
            ready.wait_for()
            page.mouse.move(0, 0)
            page.mouse.down()
            page.mouse.move(w-1, 1, steps=4)
            page.mouse.up()
            assert not ready.locator('.confirm').count()
            assert page.evaluate("window.testBoxes.length") == 0
            page.mouse.move(w/2, h/2)
            page.mouse.down()
            page.mouse.move(w/4, h/4, steps=4)
            page.mouse.up()
            ready.locator('.area').wait_for()
            assert page.evaluate("window.testBoxes.length") == 0
            ready.locator('.confirm').click()
            page.wait_for_function("window.testBoxes.length === 1")
            result = page.evaluate("window.testBoxes[0]")
            assert result["generation"] == 15
            assert all(abs(x-y) < 0.006 for x, y in zip(result["area"], [.25,.25,.5,.5])), result
            page.goto(view)
            ready.get_by_role("button", name="Сетка" if lang == 'ru' else "Grid").click()
            ready.locator('.cell').nth(4).click()
            assert ready.locator('.cell').count() == 9
            ready.locator('.cell').first.click()
            page.add_style_tag(content="body{background:linear-gradient(120deg,#153853,#141320)}")
            page.screenshot(path=OUTPUT / f"widget-crop-{lang}{scale}.png", scale="css")
            ready.locator('.confirm').click()
            page.wait_for_function("window.testBoxes.length === 1")
            result = page.evaluate("window.testBoxes[0]")
            assert all(abs(x-y)<1e-6 for x,y in zip(result["area"], [1/3,1/3,4/9,4/9])), result
            assert not errors, errors
            print("Passed drag, clipping, confirmation and zoom", scale, lang)
        finally:
            page.close()
    for lang, flags in (("ru",""),("en","&duplicate"),("ru","&quiet")):
        page = browser.new_page(viewport={"width":1050,"height":805})
        page.set_default_timeout(8000)
        errors = []
        page.on("pageerror", lambda e: errors.append(str(e)))
        try:
            page.goto(f"{url}?mock=settings&page=island&lang={lang}{flags}")
            field = page.locator("[data-widget-field]")
            field.wait_for(timeout=45000)  # Cold transform of the full settings bundle.
            field.locator("button.primary").click()
            if flags=="&quiet":
                field.get_by_text("Проверь профиль",exact=False).wait_for()
                assert "Studio.exe" not in page.content()
                print("No private sources on call")
                continue
            field.locator("button.source").click()
            field.locator("[data-field='1']").wait_for()
            field.scroll_into_view_if_needed()
            assert "Studio.exe" not in field.inner_text()
            field.screenshot(path=OUTPUT / f"widget-numbers-{lang}.png")
            field.locator("[data-field='1']").click()
            field.get_by_text("47%",exact=True).wait_for()
            field.screenshot(path=OUTPUT / f"widget-value-{lang}.png")
            if not flags:
                field.get_by_text("48%",exact=True).wait_for()
                field.get_by_text("100%",exact=True).wait_for()
                assert "не проверено" in field.inner_text()
            else:
                page.locator('[data-widget-field="needs_field"]').wait_for()
                assert "47%" not in field.inner_text() and not field.locator("progress").count()
                field.get_by_text("Refresh numbers",exact=True).click()
                field.locator("[data-field='3']").click()
                field.get_by_text("Error",exact=True).wait_for()
            field.locator("footer button").click()
            page.locator('[data-widget-field="stopped"]').wait_for()
            assert "Studio.exe" not in field.inner_text() and not field.locator("progress").count()
            assert not errors, errors
            print("Passed source list, numbers, readings and stop", lang, flags)
        finally:
            page.close()
    page = browser.new_page(viewport={"width":1280,"height":720})
    page.goto(f"{url}?view=target&mock=grid&grid=1&mode=fields")
    fields = page.locator('[data-guide="painted"]')
    fields.wait_for()
    assert fields.locator(".tag").count() == 4
    assert fields.evaluate("e => getComputedStyle(e).pointerEvents") == "none"
    page.close()


if __name__ == "__main__":
    main(check)
