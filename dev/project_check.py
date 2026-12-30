"""Use synthetic project metadata. No live file views or real Git commands."""
from figure_check import OUTPUT, hold_reply, main, release_reply


def ready(panel):
    # Vite may still be compiling the app on a cold page. Only relax initial
    # navigation, never the shorter timeout on actions or revocation.
    choose = panel.get_by_role("button", name="Выбрать проект")
    choose.wait_for(timeout=90000)
    return choose


def exercise(browser, url):
    errors = []
    for width in (1060, 760):
        page = browser.new_page(viewport={"width": width, "height": 740}, reduced_motion="reduce")
        page.set_default_timeout(10000)
        page.on("pageerror", lambda e: errors.append(str(e)))
        start = url + "?mock=settings&page=project"
        page.goto(start)
        panel = page.locator(".project-scope")
        choose = ready(panel)
        panel.screenshot(path=OUTPUT / f"project-start-{width}.png")
        panel.get_by_role("checkbox").check()
        choose.click()
        panel.locator("pre").get_by_text("fn main()", exact=False).wait_for()
        assert "dev-1.0.0" in panel.inner_text()
        assert "Папка" not in panel.locator('pre').inner_text()
        assert "6a4d316" in panel.inner_text()
        assert panel.evaluate("""el => {
            const r = el.getBoundingClientRect(), p = el.closest('.page').getBoundingClientRect()
            return r.right < innerWidth && r.left > 0 && r.bottom <= p.bottom + 1 && el.scrollWidth <= el.clientWidth + 1
        }"""), "copy controls are clipped"
        panel.screenshot(path=OUTPUT / f"project-files-{width}.png")
        panel.get_by_role("button", name="Правки").click()
        panel.get_by_role("button", name="src/lib.rs").click()
        panel.get_by_text("Буфер 17", exact=True).wait_for()
        assert "не сохранён" in panel.inner_text().lower()
        assert "notes.txt" not in panel.inner_text()
        panel.screenshot(path=OUTPUT / f"project-changes-{width}.png")
        panel.get_by_role("button", name="Пропуски").click()
        assert "Служебная папка" in panel.inner_text()
        assert "Связанный путь" in panel.inner_text()
        assert "finance" in panel.inner_text()
        assert "PRIVATE_TOKEN" not in page.locator("body").inner_text()
        panel.screenshot(path=OUTPUT / f"project-skips-{width}.png")
        panel.get_by_role("button", name="Файлы").click()
        field = panel.get_by_role("searchbox")
        field.fill("absent")
        panel.get_by_text("Нет совпадений", exact=True).wait_for()
        field.fill("lib.rs")
        panel.get_by_text("Буфер 17", exact=True).wait_for()
        panel.get_by_role("button", name="Закрыть копию").click()
        choose.wait_for()
        assert not panel.locator("pre").count()
        assert "src/lib.rs" not in panel.inner_text()
        page.close()
    page = browser.new_page(reduced_motion="reduce")
    page.set_default_timeout(10000)
    page.on("pageerror", lambda e: errors.append(str(e)))
    page.goto(start + "&revokedproject")
    panel = page.locator(".project-scope")
    ready(panel).click()
    panel.get_by_text("Доступ к проекту закрыт", exact=True).wait_for()
    assert "LATE_RESPONSE" not in page.locator("body").inner_text()
    assert not panel.locator("pre").count()
    page.goto(start + "&slowproject")
    panel.wait_for(timeout=90000)
    hold_reply(page, "review_project")
    ready(panel).click()
    panel.get_by_role("button", name="Остановить").click()
    release_reply(page)
    assert not panel.locator("pre").count()
    assert panel.get_by_role("button", name="Выбрать проект").is_enabled()
    assert not errors, errors
    page.close()
    print("Project viewer, changes, exclusions, filtering, cancellation, late response and two widths passed")


if __name__ == "__main__":
    main(exercise)
