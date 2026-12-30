"""Reviewing two saved versions with independent text and run-property choices."""
from figure_check import main, OUTPUT


def check(browser, url):
    for lang, width, height in [("ru", 1410, 900), ("en", 1040, 730), ("ru", 760, 620), ("en", 600, 480)]:
        p = browser.new_page(viewport={"width": width, "height": height}, reduced_motion="reduce")
        errors = []
        p.on("pageerror", lambda err: errors.append(str(err)))
        p.set_default_timeout(16000)
        p.goto(f"{url}?mock=home&window&lang={lang}&paper-compare", timeout=105000)
        p.locator("[data-home] canvas[data-ready=yes]").first.wait_for(timeout=105000)

        def el(name):
            return p.locator("[data-" + name + "]").first

        def shot(name):
            p.wait_for_timeout(100)
            assert el("scroll").evaluate("s=>s.scrollWidth<=s.clientWidth+1"), (width, name)
            assert "undefined" not in el("papers").inner_text()
            p.screenshot(path=OUTPUT / f"compare-{name}-{width}.png", animations="disabled")

        p.locator("[data-nav=docs]").first.click()
        el("paper-begin").click()
        el("paper-compare").click()
        assert el("version-base").locator("option").count() == 5
        assert el("version-other").locator("option").count() == 2
        assert el("version-base").locator("option").nth(0).inner_text() != el("version-other").locator("option").nth(0).inner_text()
        el("version-read").click()
        el("version-retained").wait_for()
        assert p.locator("[data-version-item]").count() == 3
        assert el("version-prepare").is_disabled()
        assert "18.02.2027" in el('version-facts="dates"').inner_text()
        assert "98 200" in p.locator('[data-version-facts="numbers"]').last.inner_text()
        el('version-take="0"').click()
        el('version-item="0"').scroll_into_view_if_needed()
        shot("terms")
        assert el('version-take="0"').get_attribute("aria-pressed") == "true"
        assert el('version-take="1"').get_attribute("aria-pressed") == "false"
        el("version-prepare").click()
        el("version-checked").wait_for()
        assert "10 календарных дней" in el('version-result="0"').inner_text()
        assert "96 200" in el('version-result="2"').inner_text()
        assert "98 200" not in el("comparison").inner_text()
        assert not el("version-take").count()
        el("copy-save").click()
        assert el("copy-saved").inner_text().endswith(".docx")
        shot("copy")
        el("version-read").click()
        el('version-take="1"').click()
        el("version-prepare").click()
        assert "5 рабочих дней" in el('version-result="0"').inner_text()
        assert "12" in el('version-result="1"').inner_text()
        el("version-other").select_option("1")
        el("version-read").click()
        el("papers").locator("p[role=alert]").wait_for()
        assert not el("copy-save").count()
        el("version-base").select_option("3")
        el("version-read").click()
        el("version-prepare").wait_for()
        assert p.locator("[data-version-item]").count() == 2
        el('version-take="0"').click()
        el("version-prepare").click()
        el("copy-save").wait_for()
        p.evaluate("window.dispatchEvent(new Event('mika:compare-stale'))")
        el("copy-save").click()
        el("paper-begin").wait_for()
        assert "10 календарных дней" not in el("papers").inner_text()
        assert not errors, errors
        p.close()
        print("Document versions, amount kept, formatting, structural mismatch, stale revision OK", lang, width)


if __name__ == "__main__":
    main(check)
