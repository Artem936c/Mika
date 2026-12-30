"""Test the import picker with the isolated desktop mock. No live database."""
from figure_check import OUTPUT, main


def exercise(browser, url):
    page = browser.new_page(viewport={"width": 1060, "height": 760}, reduced_motion="reduce")
    page.set_default_timeout(12000)
    errors = []
    page.on("pageerror", lambda e: errors.append(str(e)))
    base = url + "?mock=settings&page=extensions"
    page.goto(base)
    launcher = page.get_by_role("button", name="Посмотреть источники")
    launcher.wait_for()
    launcher.click()
    picker = page.locator(".flows")
    rows = picker.locator(".source")
    check = picker.get_by_role("checkbox")
    link = picker.locator(".link-selected")
    picker.get_by_text("Рабочий режим", exact=True).wait_for()
    assert rows.count() == 7
    assert check.count() == 4 and not link.is_enabled()
    assert "Открой Блокнот" not in page.locator("body").inner_text()
    assert "Закрытый аргумент" not in picker.inner_text()
    assert "недоступен" in picker.inner_text().lower()
    assert picker.evaluate("el => el.scrollWidth <= el.clientWidth + 1")
    check.first.check()
    picker.get_by_role("button",name="Назад",exact=True).click()
    launcher.click()
    picker.get_by_text("Рабочий режим",exact=True).wait_for()
    assert not check.first.is_checked()
    check.first.check()
    check.nth(1).check()
    assert picker.evaluate("""el => {
      const panel=el.closest('.page').getBoundingClientRect();
      const r=el.getBoundingClientRect();
      return r.height <= panel.height && r.bottom <= panel.bottom + 1 && r.top >= panel.top - 1;
    }"""), "selection and actions should fit the same window"
    picker.get_by_role("combobox").select_option("available")
    assert rows.count()==4 and check.first.is_checked()
    picker.screenshot(path=OUTPUT / "flow-preview.png")
    picker.get_by_role("combobox").select_option("problems")
    assert rows.count()==3 and not check.count()
    picker.get_by_role("combobox").select_option("all")
    assert check.first.is_checked() and check.nth(1).is_checked()
    link.click()
    picker.get_by_text("Подключено источников — 2").wait_for()
    assert check.count()==2
    assert not link.is_enabled()
    picker.screenshot(path=OUTPUT / "flow-linked.png")
    picker.get_by_role("button",name="Назад",exact=True).click()
    launcher.click()
    picker.get_by_text("Рабочий режим",exact=True).wait_for()
    assert check.count()==2
    picker.get_by_role("button",name="Отсоединить",exact=True).first.click()
    picker.get_by_role("button",name="Отменить",exact=True).click()
    assert check.count()==2
    picker.get_by_role("button",name="Отсоединить",exact=True).first.click()
    picker.get_by_role("button",name="Да, отсоединить",exact=True).click()
    picker.get_by_text("Связь удалена. Исходник сохранён.").wait_for()
    assert check.count()==3
    page.goto(base+"&flowstale")
    launcher.click()
    check.first.check()
    link.click()
    picker.get_by_role("alert").wait_for()
    assert not link.is_enabled()
    picker.get_by_role("button",name="Обновить",exact=True).click()
    check.first.check()
    link.click()
    picker.get_by_text("Подключено источников — 1").wait_for()
    page.goto(base+"&linkedproblem")
    launcher.click()
    picker.get_by_text("Рабочий режим",exact=True).wait_for()
    picker.get_by_role("combobox").select_option("connected")
    assert rows.count()==2 and not check.count()
    assert "Старый модуль" in rows.last.inner_text()
    rows.last.get_by_role("button",name="Отсоединить",exact=True).click()
    picker.get_by_role("button",name="Да, отсоединить",exact=True).click()
    picker.get_by_text("Связь удалена. Исходник сохранён.").wait_for()
    picker.get_by_role("combobox").select_option("problems")
    assert rows.count()==3
    assert picker.get_by_role("button",name="Отсоединить",exact=True).count()==1
    page.goto(base+"&emptyflows")
    launcher.click()
    picker.get_by_text("Пока нечего переносить",exact=True).wait_for()
    assert not check.count()
    assert not errors, errors
    page.close()
    print("Read-only preview, cancellation, selected transfers, stale selection and empty state passed.")


if __name__ == "__main__":
    main(exercise)
