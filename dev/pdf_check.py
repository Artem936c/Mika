"""PDF controls, split, page order, a free overlay and an explicit scan transfer."""
from figure_check import main, OUTPUT


def check(browser, url):
    for lang, width, height in [("ru", 1410, 900), ("en", 1040, 730), ("ru", 760, 620), ("en", 600, 480)]:
        p = browser.new_page(viewport={"width": width, "height": height}, reduced_motion="reduce")
        errors = []
        p.on("pageerror", lambda err: errors.append(str(err)))
        p.set_default_timeout(8000)
        p.goto(f"{url}?mock=home&window&lang={lang}&paper-pdf", timeout=65000)
        p.locator("[data-home] canvas[data-ready=yes]").first.wait_for(timeout=55000)

        def el(s):
            return p.locator("[data-" + s + "]").first

        def shot(name):
            p.wait_for_timeout(80)
            assert el("scroll").evaluate("s=>s.scrollWidth<=s.clientWidth+1"), (width, name)
            p.screenshot(path=OUTPUT / f"pdf-{name}-{width}.png", animations="disabled")

        def load(index, order):
            el("pdf-file").select_option(str(index))
            el("pdf-load").click()
            el("pdf-range").fill(order)
            el("pdf-add").click()
            el("pdf-image").wait_for()

        def preview():
            el("pdf-preview").click()
            el("pdf-verified").wait_for()
            el("pdf-result-image").wait_for()

        p.locator("[data-nav=docs]").first.click()
        el("paper-begin").click()
        el("paper-pdf").click()
        load(0, "3, 1-2")
        el("pdf-rotate").click()
        assert "90°" in el('pdf-page="0"').inner_text()
        el('pdf-page="1"').click()
        el("pdf-required").wait_for()
        assert not el("pdf-preview").is_enabled()
        el('pdf-field="0"').fill("017")
        el('pdf-field="1"').fill("96200")
        el('pdf-field="2"').fill("Май")
        el('pdf-field="3"').check()
        el('pdf-radio="4-0"').check()
        el('pdf-field="5"').select_option("review")
        shot("fields")
        load(1, "2")
        assert p.locator("[data-pdf-page]").count() == 4
        el("pdf-move-up").click()
        assert el('pdf-page="2"').get_attribute("aria-pressed") == "true"
        el("pdf-move-down").click()
        preview()
        el('pdf-result-page="1"').click()
        el("pdf-readback").scroll_into_view_if_needed()
        text = el("pdf-readback").inner_text()
        assert all(word in text for word in ("017", "96200", "North", "In review"))
        shot("verified")
        el("copy-save").click()
        el("copy-saved").wait_for()
        assert ".pdf" in el("copy-saved").inner_text()
        el("pdf-edit").click()
        el("pdf-split").check()
        preview()
        assert "1 / 4" in el("pdf-part").inner_text()
        el("copy-save").click()
        el("copy-saved").wait_for()
        el("pdf-next").click()
        assert "2 / 4" in el("pdf-part").inner_text()
        assert "017" in el("pdf-readback").inner_text()
        el("pdf-edit").click()
        el("pdf-clear").click()
        load(2, "1")
        el("pdf-label-add").click()
        el('pdf-label="0"').fill("017")
        el("pdf-canvas").click(position={"x": 28, "y": 81})
        el("pdf-x").fill("10")
        el("pdf-y").fill("33")
        el("pdf-label-add").click()
        el('pdf-label="1"').fill("96200")
        el("pdf-x").fill("10")
        el("pdf-y").fill("46.6")
        el("pdf-canvas").scroll_into_view_if_needed()
        shot("overlay")
        preview()
        assert "96200" in el("pdf-overlays").inner_text()
        el("pdf-edit").click()

        if width in (1410, 600):
            el("paper-scan").click()
            el("scan-file").select_option("3")
            el("scan-read").click()
            el('scan-page="2"').click()
            for cell, value in [("1-0", "017"), ("1-3", "96 200")]:
                el(f'scan-cell="{cell}"').click()
                el("scan-value").fill(value)
                el("scan-confirm").click()
            el('scan-page="3"').click()
            el("scan-language").select_option("en")
            el("scan-retry").click()
            el("scan-transfer").click()
            load(0, "1")
            el('pdf-link="0"').select_option("0")
            el('pdf-link="1"').select_option("1")
            assert el('pdf-field="0"').input_value() == "017"
            assert el('pdf-field="1"').input_value() == "96200"
            preview()
            el("pdf-linked").wait_for()
            shot("source")
        el("paper-end").click()
        el("paper-begin").wait_for()
        assert "96200" not in el("papers").inner_text()
        assert not errors, errors
        p.close()
        print("AcroForm, order, split, flat overlay, source scope and close OK", lang, width)


if __name__ == "__main__":
    main(check)
