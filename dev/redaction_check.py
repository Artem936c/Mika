"""Local redaction review and the refusal path in the real Svelte page."""
from figure_check import main, OUTPUT


def check(browser, url):
    for lang, width, height in [("ru", 1410, 900), ("en", 1040, 730), ("ru", 760, 620), ("en", 600, 480)]:
        p = browser.new_page(viewport={"width": width, "height": height}, reduced_motion="reduce")
        errors = []
        p.on("pageerror", lambda err: errors.append(str(err)))
        p.set_default_timeout(8000)
        p.goto(f"{url}?mock=home&window&lang={lang}&paper-pdf&paper-redact", timeout=90000)
        p.locator("[data-home] canvas[data-ready=yes]").first.wait_for(timeout=90000)

        def el(s):
            return p.locator("[data-" + s + "]").first

        def absent(s):
            assert not p.locator("[data-" + s + "]").count(), s

        def shot(name):
            p.wait_for_timeout(70)
            assert el("scroll").evaluate("s=>s.scrollWidth<=s.clientWidth+1"), (width, name)
            p.screenshot(path=OUTPUT / f"removal-{name}-{width}.png", animations="disabled")

        def start():
            el("redact-word").click()
            assert el("redact-remove").input_value() == "ORCHID947"
            assert el("redact-keep").input_value() == "017\n96200"
            el("redact-find").click()
            el("redact-mark").wait_for()
            absent("copy-save")
            assert not el("redact-verify").is_enabled()

        def check_safe():
            el("redact-checked").wait_for()
            el("redact-result").wait_for()
            assert "ORCHID947" not in el("papers").inner_text()
            absent("redact-remove")
            absent("paper-file")
            assert p.locator("[data-redact-channel]").count() == 11
            assert el("copy-save").is_enabled()

        el("nav=docs").click()
        el("paper-begin").click()
        el("paper-redact").click()
        el("redact-open").click()
        el("redact-word").wait_for()
        shot("choose")
        start()
        assert p.locator("[data-redact-mark]").count() == 2
        el("redact-ack").click()
        el('redact-page="2"').click()
        el("redact-mark").wait_for()
        assert p.locator("[data-redact-mark]").count() == 1
        el("redact-uncertain").wait_for()
        el("redact-ack").click()
        assert el("redact-verify").is_enabled()
        el("redact-draw").scroll_into_view_if_needed()
        if width >= 1000:
            b = el("redact-draw").bounding_box()
            x, y = b["x"] + b["width"] * 0.2, b["y"] + b["height"] * 0.43
            p.mouse.move(x, y)
            p.mouse.down()
            p.mouse.move(x + b["width"] * 0.26, y + 22, steps=8)
            p.mouse.up()
        else:
            el("redact-add").click()
        el("redact-manual").wait_for()
        assert not el("redact-verify").is_enabled()
        el("redact-drop").click()
        el("redact-ack").click()
        el("redact-draw").scroll_into_view_if_needed()
        shot("areas")
        el("redact-verify").click()
        el("redact-blocked").wait_for()
        absent("copy-save")
        absent("redact-result")
        shot("blocked")
        el("redact-verify").click()
        check_safe()
        el('redact-page="2"').click()
        el("redact-result").wait_for()
        el("redact-checked").scroll_into_view_if_needed()
        shot("verified")
        el("copy-save").click()
        el("copy-saved").wait_for()
        assert ".pdf" in el("copy-saved").inner_text()
        el("redact-report").click()
        el("copy-save").click()
        assert ".json" in p.locator("[data-copy-saved]").nth(1).inner_text()
        assert "ORCHID947" not in el("papers").inner_text()

        if width in (1410, 600):
            el("paper-pdf").click()
            el("pdf-load").click()
            el("pdf-range").fill("1")
            el("pdf-add").click()
            el("pdf-image").wait_for()
            for i, text in enumerate(["017", "96200", "ORCHID947"]):
                el(f'pdf-field="{i}"').fill(text)
            el("pdf-preview").click()
            el("pdf-result-image").wait_for()
            el("pdf-redact").click()
            el("redact-draft").wait_for()
            start()
            el("redact-ack").click()
            el("redact-verify").click()
            check_safe()

        el("paper-end").click()
        el("paper-begin").wait_for()
        assert "ORCHID947" not in el("papers").inner_text()
        assert not errors, errors
        p.close()
        print("Review, manual area, failed gate, clean preview, PDF and count-only report OK", lang, width)


if __name__ == "__main__":
    main(check)
