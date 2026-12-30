"""Frame-by-frame tester and character draw budget, entirely local."""
from figure_check import OUTPUT, main
from vrm_check import sample


def check(browser, url):
    page = browser.new_page(viewport={"width": 1220, "height": 865})
    errors = []
    page.on("pageerror", lambda error: errors.append(str(error)))
    page.goto(url + "src/dev/character-fixture.html")
    page.locator("body[data-ready=yes]").wait_for(timeout=45000)
    def jump(tick):
        page.locator("#time").evaluate("""(e,value) => {
            e.value=value;
            e.dispatchEvent(new Event('input', {bubbles:true}));
        }""", tick)
    jump(2400)
    assert page.locator("body").get_attribute("data-cue") == "show"
    page.locator("#next").click()
    assert float(page.locator("#time").input_value()) > 2400
    page.locator("#prev").click()
    assert abs(float(page.locator("#time").input_value()) - 2400) < 1
    page.screenshot(path=OUTPUT / "bench.png")
    page.locator("#persona").select_option("calm")
    for fps in [30,60,120]:
        page.locator("#fps").select_option(str(fps))
        jump(3300)
        assert page.locator("body").get_attribute("data-cue") == "stop"
        jump(6520)
        assert page.locator("body").get_attribute("data-cue") == "neutral"
        jump(7150)
        assert page.locator("body").get_attribute("data-cue") == "joy"
    page.locator("#model").set_input_files({"name":"sample.vrm", "mimeType":"model/gltf-binary", "buffer":sample("1")})
    page.locator("body[data-model=vrm]").wait_for(timeout=25000)
    jump(4300)
    page.screenshot(path=OUTPUT / "bench-vrm.png")
    assert page.locator("body").get_attribute("data-cue") == "show"
    page.locator("#builtin").click()
    page.locator("body[data-model=mika]").wait_for()
    assert not errors, errors
    print("Frame inspection, original, gesture boundary, local VRM, restored original passed")
    page.close()


if __name__ == "__main__":
    main(check)
