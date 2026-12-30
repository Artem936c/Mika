"""Confirm dev settings never silently select the public updater."""
from figure_check import APP_VERSION, main, OUTPUT


def check_profile(browser, url):
    for locale in ("ru", "en"):
        errors = []
        page = browser.new_page(viewport={"width": 1100, "height": 760}, reduced_motion="reduce")
        page.on("pageerror", lambda error: errors.append(str(error)))
        page.set_default_timeout(12000)
        page.goto(url + "?mock=settings&page=general&lang=" + locale)
        address = page.get_by_placeholder("https://…/mika-update.json")
        address.wait_for(timeout=90000)  # cold Vite transforms on Windows
        panel = address.locator("..")
        assert APP_VERSION in panel.inner_text() and "Mika Dev" in panel.inner_text()
        assert "github.com" not in panel.inner_text() and address.input_value() == ""
        check = panel.get_by_role("button", name="Проверить" if locale == "ru" else "Check", exact=True)
        startup = panel.get_by_role("checkbox")
        assert check.is_disabled() and startup.is_disabled() and not startup.is_checked()
        panel.screenshot(path=OUTPUT / f"profile-{locale}.png")
        test_url = "https://example.org/test-manifest.json"
        heading = panel.get_by_text(APP_VERSION, exact=False)
        address.fill(test_url)
        heading.first.click()
        assert check.is_enabled() and startup.is_disabled() and not startup.is_checked()
        address.fill("  ")
        heading.first.click()
        assert check.is_disabled() and startup.is_disabled() and not startup.is_checked()
        page.goto(url + "?mock=settings&page=general&own_update&lang=" + locale)
        address.wait_for()
        assert address.input_value().startswith("https://") and check.is_enabled()
        assert startup.is_disabled() and not startup.is_checked()
        assert not errors, errors
        page.close()
    print("RC settings in both languages, manual channel only, old profile and reset passed")


if __name__ == "__main__":
    main(check_profile)
