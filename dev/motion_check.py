"""Time and animation checks with the real renderers. No user model or microphone."""
from figure_check import OUTPUT, main


def check(browser, url):
    for lang in ["ru", "en"]:
        page = browser.new_page(viewport={"width": 1160, "height": 740})
        errors = []
        page.on("pageerror", lambda error: errors.append(str(error)))
        page.goto(url + f"?mock=settings&page=persona&window&lang={lang}")
        canvas = page.locator(".pers canvas[data-ready=yes]")
        canvas.wait_for(timeout=45000)
        slider = page.locator("[data-motion-percent]")
        slider.wait_for(timeout=2600)
        page.evaluate("""async () => {
            window.model = (await import('/src/lib/model/state.svelte.ts')).model;
        }""")
        for value in [0, 50, 125]:
            slider.evaluate("""(el, percent) => {
                el.value = percent;
                el.dispatchEvent(new Event('change', {bubbles:true}));
            }""", value)
            page.wait_for_function(f"model.look.motion_percent === {value}")
            page.wait_for_timeout(180)
            start = canvas.evaluate("c=>c.toDataURL()")
            page.wait_for_timeout(430)
            assert (canvas.evaluate("c=>c.toDataURL()") == start) == (value == 0)
        page.emulate_media(reduced_motion="reduce")
        page.wait_for_timeout(430)
        start = canvas.evaluate("c=>c.toDataURL()")
        page.wait_for_timeout(430)
        assert canvas.evaluate("c=>c.toDataURL()") == start
        assert page.evaluate("model.look.motion_percent") == 125
        assert not errors, errors
        page.screenshot(path=OUTPUT / f"motion-{lang}.png")
        print(lang, "0, 50, 125%, system motion limit and setting preservation passed")
        page.close()


if __name__ == "__main__":
    main(check)
