"""Local settings flow, simulated two-step login. No account, phone or network."""
from figure_check import OUTPUT, main


def check(browser, url):
    for lang, width, args in [("ru", 1000, "twoStep"), ("en", 730, "savedLogin")]:
        page = browser.new_page(viewport={"width": width, "height": 620})
        errors = []
        page.on("pageerror", lambda error: errors.append(str(error)))
        page.set_default_timeout(15000)
        try:
            page.goto(f"{url}?mock=settings&page=extensions&lang={lang}&{args}")
            panel = page.locator(".personal-telegram")
            panel.wait_for(timeout=45000)
            panel.locator("button.heading").click()
            panel.locator(".actions button").first.wait_for()
            panel.scroll_into_view_if_needed()
            assert panel.evaluate("e => e.scrollWidth <= e.clientWidth + 1")
            page.screenshot(path=OUTPUT / f"telegram-link-{lang}.png", animations="disabled")
            if args == "twoStep":
                link = panel.locator(".actions .pri")
                assert link.is_disabled()
                first, key = panel.locator(".keys .fld").all()
                first.fill("123")
                key.fill("z" * 32)
                assert key.get_attribute("type") == "password"
                assert link.is_disabled()
                key.fill("a" * 32)
                panel.get_by_role("checkbox").check()
                link.click()
                secret = panel.locator("input[type=password]")
                secret.wait_for()
                secret.fill("simulated")
                secret.press("Enter")
            else:
                assert panel.locator(".keys").count() == 0
                panel.locator(".actions .pri").click()
            panel.locator(".account").wait_for()
            assert "@demo_account" in panel.inner_text()
            assert "simulated" not in panel.inner_text()
            assert not panel.locator("input").count()
            panel.locator(".details .bt").click()
            panel.locator(".keys").wait_for()
            assert panel.locator(".actions .pri").is_disabled()
            assert not errors, errors
            print(lang, "separate session, clear secrets and disconnect passed")
        finally:
            page.close()


if __name__ == "__main__":
    main(check)
