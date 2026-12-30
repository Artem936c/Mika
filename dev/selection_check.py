"""Selection card behavior with mock data. No Windows clipboard access."""
from figure_check import main, OUTPUT


def check_selection(browser, url):
    for case in ("loss", "stable", "changed"):
        changed = case == "changed"
        page = browser.new_page(viewport={"width": 980, "height": 740}, reduced_motion="reduce")
        page.set_default_timeout(12000)
        errors = []
        page.on("pageerror", lambda e: errors.append(str(e)))
        page.goto(url + "?mock=selection&" + case)
        card = page.locator(".sel").filter(has_text="Прошу прислать акт")
        card.wait_for(timeout=45000)
        paste = card.get_by_role("button", name="Вставить вместо выделенного")
        card.get_by_role("button", name="Объяснить").click()
        card.get_by_role("status").wait_for(state="hidden")
        assert not paste.count()
        card.get_by_role("button", name="Короче").click()
        card.locator(".preview").get_by_text("Пришлите акт за октябрь до пятницы.").wait_for()
        card.get_by_role('button',name='Показать изменения').click()
        assert card.locator('.preview del').inner_text()
        assert card.locator('.preview ins').inner_text()
        card.get_by_role('button',name='Показать результат').click()
        if case=="loss":
            assert card.locator('.mismatch').count()==1
            assert not paste.count()
            assert not errors,errors
            card.screenshot(path=OUTPUT/"selection-facts.png")
            page.close()
            continue
        paste.click(trial=True)
        assert card.evaluate("e => e.scrollWidth <= e.clientWidth + 1")
        card.screenshot(path=OUTPUT / "selection-preview.png")
        paste.click()
        card.get_by_text("Выделение изменилось. Выдели текст заново." if changed else "Вставлено", exact=True).wait_for()
        assert not paste.count()
        if changed:
            assert card.locator('.preview').count()==1, 'The user lost the rewrite when focus changed'
            assert 'Пришлите акт за октябрь до пятницы.' in card.locator('.preview').inner_text()
            card.screenshot(path=OUTPUT / "selection-stale.png")
        if not changed:
            card.locator('[data-save-quote]').click()
            card.get_by_text('Цитата сохранена в заметках.').wait_for()
            assert card.locator('[data-save-quote]').is_disabled()
            card.locator('[data-compare-quote]').select_option(index=1)
            card.get_by_text('Редакции сверены. Оригинал сохранён в заметках.').wait_for()
            card.locator('[data-recipes]').click()
            card.locator('[data-recipe-name]').fill('Без лишних пробелов')
            card.locator('[data-operation]').select_option('compact')
            card.locator('[data-save-recipe]').click()
            card.locator('[data-skill]').filter(has_text='Без лишних пробелов').click()
            card.locator('[data-local]').wait_for()
            assert card.locator('.preview').count()==1
            assert paste.count()==1
            card.get_by_role('button',name='Короче').click()
            card.locator('.preview').get_by_text('Пришлите акт за октябрь до пятницы.').wait_for()
            assert not card.locator('[data-local]').count()
        card.get_by_role("button", name="Убрать").click()
        card.wait_for(state="hidden")
        assert not errors, errors
        page.close()
    print("Selection preview, explanation, stale target, paste and close passed.")


if __name__ == "__main__":
    main(check_selection)
