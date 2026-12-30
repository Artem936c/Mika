"""Exercise the local editor UI against synthetic responses, including adverse outcomes."""
from figure_check import main, OUTPUT


def check(browser, url):
    for lang, width, height in [("ru", 1410, 900), ("en", 1040, 730), ("ru", 760, 620), ("en", 600, 480)]:
        p = browser.new_page(viewport={"width": width, "height": height}, reduced_motion="reduce")
        errors = []
        p.on("pageerror", lambda err: errors.append(str(err)))
        p.set_default_timeout(18000)
        p.goto(f"{url}?mock=home&window&lang={lang}&paper-editor", timeout=105000)
        p.locator("[data-home] canvas[data-ready=yes]").first.wait_for(timeout=105000)

        def el(name):
            return p.locator("[data-editor-" + name + "]").first

        def trigger(kind):
            p.evaluate("detail=>window.dispatchEvent(new CustomEvent('mika:editor',{detail}))", kind)

        def shot(name):
            p.wait_for_timeout(130)
            assert p.locator("[data-scroll]").first.evaluate("s=>s.scrollWidth<=s.clientWidth+1"), (width, name)
            assert "undefined" not in p.locator("[data-editor]").inner_text()
            p.screenshot(path=OUTPUT / f"editor-{name}-{width}.png", animations="disabled")

        def stage(name):
            el(f'stage="{name}"').wait_for()

        def start(index):
            if el("relist").count():
                el("relist").click()
            el(f'choose="{index}"').click()
            stage("ready")

        def preview(text):
            el("replacement").fill(text)
            el("preview").click()
            stage("review")

        p.locator("[data-nav=docs]").first.click()
        el("begin").click()
        el('choose="0"').wait_for()
        assert p.locator("[data-editor-window]").count() == 6
        assert not el('choose="5"').count()
        for i in [0, 1]:
            assert "Договор.docx" in el(f'window="{i}"').inner_text()
        shot("windows")
        start(1)
        assert "2 · Word · 16.0.17726.20160" in el("release").inner_text()
        assert "15 %" in el("original").inner_text()
        el("shorten").click()
        stage("review")
        assert "https://example.org/offer" in el("proposal").inner_text()
        assert el("insert").is_disabled()
        el("copy").click()
        assert el("saved").inner_text().endswith(".txt")
        el("accept").scroll_into_view_if_needed()
        shot("autosave")
        el("accept").check()
        trigger("input")
        el("insert").click()
        stage("paused")
        assert not el("insert").count() and not el("backup").count()
        el("continue").click()
        stage("review")
        assert el("rebased").count() and el("insert").is_disabled()
        el("accept").check()
        el("insert").click()
        stage("applied")
        assert not el("insert").count()
        el("undo").click()
        stage("review")
        assert el("insert").is_disabled()
        el("accept").check()
        el("insert").click()
        stage("undone")
        assert not el("undo").count()
        assert "На данный момент" in el("proposal").inner_text()
        start(0)
        preview("2.1 Срок — 10 календарных дней.")
        assert not el("accept").count()
        el("insert").click()
        stage("applied")
        trigger("overlap")
        el("undo").click()
        stage("conflict")
        assert "10 календарных" in el("before").inner_text()
        assert "5 рабочих" in el("proposal").inner_text()
        assert "12 календарных" in el("current").inner_text()
        assert not el("insert").count()
        el("copy").click()
        el("saved").wait_for()
        el("current").scroll_into_view_if_needed()
        shot("conflict")
        start(2)
        el("replacement").fill("=BAD()")
        el("preview").click()
        el("error").wait_for()
        assert not el("insert").count()
        preview("Сверка назначена на 18.02.2027")
        assert "18.02.2027" in p.locator(".editor-facts").inner_text()
        trigger("lost")
        el("insert").click()
        stage("unverified")
        assert not el("insert").count() and not el("backup").count()
        el("verify").scroll_into_view_if_needed()
        shot("excel-readback")
        el("verify").click()
        stage("applied")
        start(3)
        preview("Март")
        trigger("close")
        el("insert").click()
        stage("detached")
        assert not el("insert").count()
        el("backup").click()
        el("saved").wait_for()
        el("saved").scroll_into_view_if_needed()
        shot("powerpoint-closed")
        start(4)
        preview("Встреча в пятницу")
        el("accept").check()
        el("insert").click()
        el("undo").click()
        stage("paused")
        el("continue").scroll_into_view_if_needed()
        shot("notepad-reselect")
        el("continue").click()
        stage("review")
        assert el("insert").is_disabled()
        trigger("stop")
        el("accept").check()
        el("insert").click()
        el("error").wait_for()
        assert not el("proposal").count() and not el("backup").count()
        el("end").click()
        el("begin").wait_for()
        assert not errors, errors
        p.close()
        print("Two same titles, pause, rebase, targeted undo, conflict, unverified result, stop OK", lang, width)


if __name__ == "__main__":
    main(check)
