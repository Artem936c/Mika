"""Exercise only the desktop test fixtures. No access to the owner's documents."""
from figure_check import OUTPUT, hold_reply, main, release_reply


def exercise(browser, url):
    page = browser.new_page(viewport={"width": 1040, "height": 790}, reduced_motion="reduce")
    page.set_default_timeout(9000)
    errors = []
    page.on("pageerror", lambda e: errors.append(str(e)))
    start = url + "?mock=settings&page=tools"
    page.goto(start)
    review = page.locator(".doc-review")
    review.wait_for(timeout=90000)
    select = review.get_by_role("button", name="Проверить файлы")
    select.click()
    review.get_by_text("Смета.xlsx", exact=True).wait_for()
    assert review.locator("details").count() == 3
    assert "Прочитано" in review.inner_text()
    assert "Частично" in review.inner_text()
    assert "Пропущено" in review.inner_text()
    assert "Секретная сумма" not in page.locator("body").inner_text()
    review.locator("summary").nth(1).click()
    assert "лимит страниц" in review.inner_text().lower()
    assert "стр. 60" in review.inner_text()
    assert "0123456789ab" in review.inner_text()
    review.locator("summary").nth(2).click()
    assert "защищён" in review.inner_text().lower()
    for width in (1040, 760):
        page.set_viewport_size({"width": width, "height": 790})
        page.wait_for_function("w => innerWidth === w", arg=width)
        page.wait_for_timeout(120)
        assert review.evaluate("""el => {
            const rect = el.getBoundingClientRect();
            return el.scrollWidth <= el.clientWidth + 1 && rect.left >= 0 && rect.right <= innerWidth;
        }"""), 'the report must be fully visible at the window edges'
        review.screenshot(path=OUTPUT / f"documents-{width}.png", animations="disabled")
    review.get_by_role("button", name="Закрыть отчёт").click()
    assert not review.locator("details").count()
    page.goto(start + "&slowdocs=1")
    review.wait_for(timeout=90000)
    hold_reply(page, "review_documents")
    select.click()
    review.get_by_role("button", name="Остановить").click()
    review.get_by_text("Проверка остановлена", exact=True).wait_for()
    release_reply(page)
    review.get_by_text("Проверка остановлена", exact=True).wait_for()
    assert not review.locator("details").count()
    assert select.is_enabled()
    assert not errors, errors
    page.close()
    print("Local file preview, disclosure limits, protected files, narrow layout and cancellation passed")


if __name__ == "__main__":
    main(exercise)
