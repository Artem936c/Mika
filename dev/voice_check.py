"""Play the built-in Russian speech sample. No microphone, Telegram or model."""
from hashlib import sha256
from urllib.parse import urlsplit
from figure_check import FRONT, OUTPUT, main


def check_voice(browser, url):
    expected = (FRONT / "src/assets/voice/mika-intro.mp3").read_bytes()
    assert sha256(expected).hexdigest() == "a140664ede72d0af9cdcf7dbd5bcc8d16ff0c0fa787525325821b36711715b99"
    for locale, width in (("ru", 1030), ("en", 820)):
        page = browser.new_page(viewport={"width": width, "height": 754},
                                reduced_motion="reduce" if locale == "en" else "no-preference")
        page.set_default_timeout(7500)
        errors, outside = [], []
        page.on("pageerror", lambda error: errors.append(str(error)))
        page.on("request", lambda req: outside.append(req.url) if urlsplit(req.url).hostname not in (None,"127.0.0.1") else None)
        page.goto(url + "?mock=settings&page=voice&lang=" + locale)
        demo=page.locator(".voice-sample")
        demo.wait_for()
        line = "Привет, я Мика и меня сильно прокачали" if locale == "ru" else "Hi, I’m Mika, and I’ve had a major upgrade."
        assert line in demo.inner_text()
        media=demo.locator("audio")
        button=demo.get_by_role("button")
        assert media.evaluate("e => e.paused && !e.autoplay")
        assert not demo.locator("img").evaluate_all("(items) => items.some(item => item.complete && !item.naturalWidth)")
        assert demo.evaluate("e => e.scrollWidth <= e.clientWidth + 1")
        await_time="() => document.querySelector('.voice-sample audio').currentTime > 0.25"
        page.wait_for_function("() => document.querySelector('.voice-sample audio').readyState === 4")
        page.context.set_offline(True)
        button.click()
        page.wait_for_function(await_time)
        assert media.evaluate("e => e.duration > 4 && e.duration < 4.5")
        assert demo.locator(".wave .heard").count()
        demo.screenshot(path=OUTPUT / f"voice-{locale}.png")
        button.click()
        assert media.evaluate("e => e.paused && e.currentTime === 0")
        button.click()
        page.wait_for_function(await_time)
        if locale=="ru":
            assert demo.locator(".portrait img").count() >= 2
            page.wait_for_function("() => document.querySelector('.voice-sample audio').ended")
            assert demo.locator(".wave .heard").count()==0
        else:
            assert demo.locator(".portrait img").count()==1
            # Esc also closes settings. Check the original media object,
            # including when its DOM node has already been detached.
            original=media.element_handle()
            page.keyboard.press("Escape")
            demo.wait_for(state="detached")
            assert original.evaluate("e=>e.paused && e.currentTime===0")
        assert not errors and not outside, (errors,outside)
        page.close()
    print("Local sample played offline, stop, replay, reduced motion and both languages passed.")


if __name__=="__main__":
    main(check_voice)
