"""Exercise the stop and resume controls. No system keys are sent."""
from figure_check import main, OUTPUT


def check_requests(browser, url):
    for blocked in (False, True):
        page = browser.new_page(viewport={"width": 1080, "height": 760}, reduced_motion="reduce")
        page.set_default_timeout(8000)
        errors = []
        page.on("pageerror", lambda e: errors.append(str(e)))
        page.goto(url + "?mock=control" + ("&changed" if blocked else ""))
        card = page.locator(".task")
        card.wait_for(timeout=90000)  # allow cold Vite compilation before timing controls
        card.get_by_role("button", name="Пауза", exact=True).click()
        card.get_by_text("На паузе", exact=True).wait_for()
        assert page.locator(".plate span").inner_text().lower() == "на паузе"
        assert not card.locator(".orb").count()
        assert not page.locator(".plate .busy").count()
        card.get_by_role("button", name="Продолжить", exact=True).click()
        if blocked:
            card.get_by_role("alert").wait_for()
            card.get_by_text("На паузе", exact=True).wait_for()
            card.screenshot(path=OUTPUT / "control-blocked.png")
        else:
            card.get_by_text("Проверяю", exact=True).wait_for()
            assert page.locator(".plate span").inner_text().lower() == "проверяю"
            card.screenshot(path=OUTPUT / "control-resume.png")
            card.get_by_role("button", name="Пауза", exact=True).click()
            card.get_by_text("На паузе", exact=True).wait_for()
            page.screenshot(path=OUTPUT / "control-paused.png")
        card.get_by_role("button", name="Остановить задачу", exact=True).click()
        card.get_by_text("Остановлено", exact=True).wait_for()
        assert not card.locator(".access").count()
        assert not card.locator(".orb").count()
        assert not errors, errors
        page.close()
    for mode in ("windowaccess", "focusaccess", "cloudaccess", "inboxaccess", "documentsaccess"):
        for compact in ("", "&inchat"):
            page = browser.new_page(viewport={"width": 1080, "height": 760}, reduced_motion="reduce")
            page.set_default_timeout(12000)
            page.goto(url + "?mock=" + mode + compact)
            card = page.locator(".cf")
            card.wait_for(timeout=90000)
            scope = "разговора" if mode == "cloudaccess" else "поручения"
            card.get_by_role("button", name="Разрешить до конца " + scope).wait_for()
            assert card.get_by_role("button").count() == 2
            target = card.locator("pre").inner_text()
            if mode == "cloudaccess":
                assert "https://model.test" in target and "Отчёт" in target
            elif mode == "documentsaccess":
                assert target == r"D:\Отчёты\2026\Декабрь"
                assert "доступ к документам" in card.locator(".hd").inner_text().lower()
                assert "облак" in card.inner_text().lower()
            elif mode == "inboxaccess":
                assert target == "Telegram" and "Алексей Новиков" in card.inner_text()
                assert "доступ ко входящим" in card.locator(".hd").inner_text().lower()
            else:
                assert target == "Telegram · Telegram.exe"
            assert card.evaluate("(el) => el.scrollHeight <= el.clientHeight + 1")
            assert card.locator(".why").evaluate("(el) => el.scrollHeight <= el.clientHeight + 1")
            if mode == "focusaccess":
                assert "Esc" in card.inner_text()
            # A visible element can still be transparent or clipped by its animated
            # ancestor. Wait for the card to be usable before comparing pixels.
            card.get_by_role("button", name="Отклонить").click(trial=True)
            assert card.evaluate("""el => {
              for(let parent=el; parent; parent=parent.parentElement)
                if (+getComputedStyle(parent).opacity < .99) return false;
              return true;
            }""")
            card.screenshot(path=OUTPUT / (mode + ("-chat" if compact else "") + ".png"))
            page.close()
    page = browser.new_page(viewport={"width": 1080, "height": 760}, reduced_motion="reduce")
    page.set_default_timeout(12000)
    page.goto(url + "?mock=chat&welcome&nokey")
    local = page.get_by_role("button", name="Начать без ключа")
    local.wait_for(timeout=90000)
    page.locator(".wel").screenshot(path=OUTPUT / "welcome-local.png")
    assert page.locator(".wel .page").evaluate("el => el.scrollHeight <= el.clientHeight + 1")
    page.locator(".wel summary").click()
    page.locator(".wel details[open] input").first.wait_for()
    page.locator(".wel summary").click()
    local.click()
    page.locator(".cbar").wait_for()
    assert "тише" in page.locator(".setup").inner_text()
    page.locator(".cbar > .ib:last-child").click()
    page.locator(".iw").click()
    page.locator(".cbar").wait_for()
    page.goto(url + "?mock=settings&page=permissions&grant")
    privacy = page.locator(".cloud-access")
    privacy.get_by_text("документ «Отчёт»").wait_for(timeout=90000)
    privacy.screenshot(path=OUTPUT / "cloud-permissions.png")
    privacy.get_by_role("button", name="Отозвать доступ").click()
    privacy.get_by_text("Передача заблокирована").wait_for()
    assert not privacy.get_by_text("документ «Отчёт»").count()
    privacy.get_by_role("button", name="Снова спрашивать").click()
    privacy.get_by_text("Разрешений пока нет").wait_for()
    assert not privacy.get_by_text("документ «Отчёт»").count()
    page.goto(url + "?mock=settings&page=permissions&inbox&grant")
    sources = page.locator(".inbox-access")
    sources.get_by_text("Telegram", exact=True).wait_for(timeout=90000)
    sources.get_by_text("Outlook", exact=True).wait_for()
    sources.scroll_into_view_if_needed()
    sources.screenshot(path=OUTPUT / "inbox-sources.png")
    assert sources.evaluate("(el) => el.scrollWidth <= el.clientWidth")
    sources.get_by_role("button", name="Отозвать доступ").first.click()
    sources.get_by_text("Telegram", exact=True).wait_for(state="detached")
    sources.get_by_text("Outlook", exact=True).wait_for()
    privacy.get_by_text("документ «Отчёт»").wait_for()
    sources.get_by_role("button", name="Отозвать доступ").click()
    sources.get_by_text("Нет открытых источников").wait_for()
    privacy.get_by_text("документ «Отчёт»").wait_for()
    print("Revoking a chat kept the mailbox and cloud grants. Both sources can be revoked.")
    page.goto(url + "?mock=settings&page=providers&ask")
    page.locator(".access-layer .cf").get_by_role("button", name="Разрешить до конца разговора").wait_for(timeout=90000)
    page.screenshot(path=OUTPUT / "cloud-dialog.png")
    page.close()
    print("Local start opens chat. Cloud grant shown, revoked and cleared. Provider question visible.")
    print("Paused, rechecked and stopped. Replaced window stayed paused. Window and input prompts fit.")


if __name__ == "__main__":
    main(check_requests)
