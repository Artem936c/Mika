"""Exercise the UI at the smallest supported window and on a large desktop."""
from figure_check import main, OUTPUT


def check_layout(browser, url):
    problems = []

    def check(ok, label):
        if not ok:
            problems.append(f"{lang} {label}")

    def fits(locator, label):
        delta = locator.evaluate("e => e.scrollWidth - e.clientWidth")
        check(delta <= 1, f"{label} overflows by {delta}px")

    def visible(control, label):
        check(control.evaluate("""e => {
            const r=e.getBoundingClientRect()
            return r.top >= 0 && r.bottom <= innerHeight && r.right <= innerWidth &&
              r.left >= 0 && e.contains(document.elementFromPoint(r.left+r.width/2,r.top+r.height/2))
        }"""), label)

    for lang in ("ru", "en"):
        page = browser.new_page(viewport={"width": 1380, "height": 867}, reduced_motion="reduce")
        page.set_default_timeout(30000)
        page.on("pageerror", lambda error: problems.append(str(error)))
        page.goto(f"{url}?mock=home&window&welcome&nokey&lang={lang}", timeout=90000)
        page.locator(".wel .local button").wait_for(timeout=90000)
        page.evaluate("document.fonts.ready")
        page.screenshot(path=OUTPUT / f"first-{lang}.png", animations="disabled")
        gap = page.locator(".wel .nav").bounding_box()["y"] - page.locator(".wel details").evaluate(
            "e => e.getBoundingClientRect().bottom")
        check(gap < 130, f"first-run actions separated by {gap:.0f}px")
        page.set_viewport_size({"width": 620, "height": 460})
        visible(page.locator(".wel .local button"), "local setup button clipped")
        visible(page.locator(".wel .nav .pri"), "first-run next button clipped")
        page.locator(".wel summary").click()
        provider = page.locator(".wel .form").first
        provider.locator("[role=radio]").last.wait_for()
        field = provider.locator(".mp input").first
        field.scroll_into_view_if_needed()
        fits(page.locator(".wel .page"), "first-run page")
        fits(provider, "provider tabs")
        check(field.bounding_box()["width"] >= 130, "model field cannot show a short model ID")
        page.screenshot(path=OUTPUT / f"provider-{lang}.png", animations="disabled")
        page.locator(".wel .page").evaluate("p => p.scrollTop=p.scrollHeight")
        page.locator(".wel .nav .pri").click()
        visible(page.locator(".wel .stack .switch").first, "first privacy choice starts off screen")
        page.locator(".wel .nav .bt:not(.pri)").click()
        page.locator(".wel .local button").click()
        page.locator("[data-home]").wait_for()
        nav = page.locator("nav:has([data-nav=chat])")
        check(nav.evaluate("""e => {
            const s=getComputedStyle(e)
            return e.scrollHeight <= e.clientHeight || s.colorScheme.includes('dark') || s.scrollbarColor!=='auto'
        }"""), "light scrollbar in dark navigation")
        page.locator("[data-nav=chat]").click()
        page.locator(".msgs .empty").wait_for()
        for width, height in ((620, 460), (1160, 751), (1600, 950)):
            page.set_viewport_size({"width": width, "height": height})
            if width > 620:
                page.locator(".stagecol .girlbox canvas[data-ready=yes]").wait_for()
                check(page.locator(".stagecol").evaluate("""stage => {
                    const avatar=stage.querySelector('.girlbox').getBoundingClientRect()
                    const halo=stage.querySelector('.halo').getBoundingClientRect()
                    const y=(halo.top+halo.bottom)/2
                    return y>avatar.top && y<avatar.bottom &&
                        Math.abs(avatar.left+avatar.right-halo.left-halo.right)<2
                }"""), f"glow detached from the avatar at {width}×{height}")
            page.wait_for_timeout(220)
            check(page.locator(".msgs .empty").evaluate("""hint => {
                const r=hint.getBoundingClientRect(), list=hint.closest('.msgs')
                const box=list.getBoundingClientRect()
                return Math.abs((box.top+box.bottom-r.top-r.bottom)/2)<3 &&
                    list.scrollHeight<=list.clientHeight+1
            }"""), f"empty chat hint off center at {width}×{height}")
            page.screenshot(path=OUTPUT / f"chat-{width}-{lang}.png", animations="disabled")
        page.set_viewport_size({"width": 620, "height": 460})
        page.locator("[data-nav=persona]").click()
        page.locator(".pers .scale").first.wait_for()
        page.wait_for_timeout(420)
        panel = page.locator(".app section.page")
        fits(panel, "character settings")
        fits(page.locator(".pers"), "character columns")
        page.screenshot(path=OUTPUT / f"character-{lang}.png", animations="disabled")
        tabs = page.locator(".app .side nav button")
        tabs.nth(8).click()
        page.locator(".themes .tile").first.wait_for()
        fits(page.locator(".themes"), "theme choices")
        page.screenshot(path=OUTPUT / f"themes-{lang}.png", animations="disabled")
        tabs.nth(1).click()
        page.locator(".form .mp").first.wait_for()
        for field in page.locator(".app .page .mp input").all()[1:]:
            field.fill("a-very-long-vision-model-" * 5)
        for title in page.locator(".app .prov .what").all():
            fits(title, "long model name overlaps provider title")
        page.locator(".app .prov").last.scroll_into_view_if_needed()
        page.screenshot(path=OUTPUT / f"long-model-{lang}.png", animations="disabled")
        panel.evaluate("p => p.scrollTop=p.scrollHeight")
        check(panel.evaluate("p => p.scrollTop>100"), "no scrollable provider form")
        tabs.nth(2).click()
        mode = page.locator("[data-prompt-mode]")
        mode.wait_for()
        page.wait_for_timeout(420)
        check(panel.evaluate("p => p.scrollTop<=1"), "settings retained the previous page's scroll position")
        visible(mode.locator(".all"), "permission choices hidden when switching pages")
        panel.evaluate("p=>p.scrollTop=0")
        mode.locator(".all").click()
        warning = mode.locator("[data-mode-warning]")
        warning.wait_for()
        page.wait_for_timeout(400)
        for button in warning.get_by_role("button").all():
            visible(button, "full access choice off screen")
        visible(warning.locator("strong"), "warning title hidden under fixed header")
        page.screenshot(path=OUTPUT / f"confirm-{lang}.png", animations="disabled")
        warning.get_by_role("button", name="Отмена" if lang == "ru" else "Cancel", exact=True).click()
        check(mode.locator(".all").get_attribute("aria-pressed") == "false", "cancel enabled automatic mode")
        visible(mode.locator(".all"), "cannot see current mode after cancellation")
        for target, selector, title in [(2, ".perm", "audit"), (7, ".voice-sample", "voice"),
                                        (10, ".tiles", "costs")]:
            tabs.nth(target).click()
            panel.locator(selector).first.wait_for()
            page.wait_for_timeout(400)
            body = panel.locator(".body")
            fits(body, title)
            if title == "audit":
                panel.evaluate("p => p.scrollTop=p.scrollHeight")
            if title == "costs":
                panel.locator(".model").first.scroll_into_view_if_needed()
            if title == "voice":
                panel.locator("input[type=range]").first.scroll_into_view_if_needed()
            page.screenshot(path=OUTPUT / f"{title}-{lang}.png", animations="disabled")
            if title == "voice":
                panel.evaluate("p => p.scrollTop=p.scrollHeight")
                caption = panel.locator(".lab:has(.mp) .lbl").last
                visible(caption, "recognition model label hidden behind settings title")
                title_bottom = page.locator(".app .page-title").evaluate("e => e.getBoundingClientRect().bottom")
                check(caption.bounding_box()["y"] >= title_bottom - 1, "recognition model label partly obscured")
                page.screenshot(path=OUTPUT / f"recognition-{lang}.png", animations="disabled")
        page.close()
    assert not problems, "\n" + "\n".join(problems)
    print("Desktop setup, model choice, compact settings, navigation and consent visibility passed in RU and EN.")


if __name__ == "__main__":
    main(check_layout)
