"""Checked-copy review, unsupported sources, stale grants and missing converters."""
from figure_check import main, OUTPUT


def check(browser, url):
    for lang, width, height in [("ru", 1410, 900), ("en", 1040, 730), ("ru", 760, 620), ("en", 600, 480)]:
        p = browser.new_page(viewport={"width": width, "height": height}, reduced_motion="reduce")
        errors = []
        p.on("pageerror", lambda err: errors.append(str(err)))
        p.set_default_timeout(13000)
        p.goto(f"{url}?mock=home&window&lang={lang}&paper-legacy", timeout=105000)
        p.locator("[data-home] canvas[data-ready=yes]").first.wait_for(timeout=105000)

        def el(name):
            return p.locator("[data-" + name + "]").first

        def select(index, available=True):
            el("legacy-file").select_option(str(index))
            el("legacy-probe").click()
            el("legacy-ready" if available else "legacy-unavailable").wait_for()

        def shot(name):
            p.wait_for_timeout(100)
            assert el("scroll").evaluate("s=>s.scrollWidth<=s.clientWidth+1"), (width, name)
            assert "NEEDS_IMPORT" not in el("papers").inner_text()
            p.screenshot(path=OUTPUT / f"legacy-{name}-{width}.png", animations="disabled")

        p.locator("[data-nav=docs]").first.click()
        el("paper-begin").click()
        el("legacy-file").wait_for()
        assert el("paper-legacy").get_attribute("aria-pressed") == "true"
        assert not el("copy-save").count()
        for i, ext in enumerate(["docx", "docx", "xlsx", "xlsx", "pptx", "pptx"]):
            select(i)
            assert el("legacy-pdf").count() == i % 2
            el("legacy-modern").click()
            el("legacy-report").wait_for()
            if i in (0, 1, 4, 5):
                assert p.locator("[data-legacy-pair] img").count() == 2
                if i == 5:
                    shot("compare")
            else:
                assert {"Items!E2","96200"}.issubset(set(el('legacy-check="results"').inner_text().split()))
            el("legacy-matches").locator("summary").click()
            el('legacy-check="cells"' if i in (2, 3) else 'legacy-check="text"').wait_for()
            if i == 3:
                shot("formulas")
            el("copy-save").click()
            assert el("copy-saved").inner_text().endswith("." + ext)
            assert not el("copy-save").count()
            if i % 2:
                el("legacy-again").click()
                el("legacy-pdf").click()
                el("legacy-report").wait_for()
                el("copy-save").click()
                assert el("copy-saved").inner_text().endswith(".pdf")
        el("legacy-file").select_option("6")
        el("legacy-blocked").wait_for()
        assert not el("legacy-probe").count()
        for i in range(7, 11):
            select(i)
            el("legacy-modern").click()
            el("papers").locator("p[role=alert]").wait_for()
            assert not el("copy-save").count()
        select(2)
        el("legacy-modern").click()
        el("legacy-report").wait_for()
        p.evaluate("window.dispatchEvent(new Event('mika:legacy-stale'))")
        el("copy-save").click()
        el("paper-begin").wait_for()
        assert "Items!E2" not in el("papers").inner_text()
        el("paper-begin").click()
        p.evaluate("window.dispatchEvent(new Event('mika:legacy-missing'))")
        for i in range(6):
            select(i, available=False)
            assert not el("legacy-modern").count()
            assert not el("legacy-pdf").count()
        shot("missing")
        el("paper-end").click()
        el("paper-begin").wait_for()
        assert not errors, errors
        p.close()
        print("Six imports, three PDF targets, no converter, hidden, active, old grant OK", lang, width)


if __name__ == "__main__":
    main(check)
