"""Actual Svelte renderers, with only the native event transport substituted."""
from figure_check import OUTPUT, main


def check(browser, url):
    page = browser.new_page(viewport={"width": 560, "height": 470})
    page.set_default_timeout(13000)
    errors = []
    page.on("pageerror", lambda error: errors.append(str(error)))
    page.goto(url + "?view=avatar&mock=idle")
    canvas = page.locator("canvas[data-mika-figure][data-ready=yes]")
    canvas.wait_for(timeout=45000)
    page.evaluate("""async () => {
      const { onLiveEvent, bodyTrack } = await import('/src/lib/model/live.svelte.ts');
      window.aim = (revision, relative) => onLiveEvent({type:'body_target', source:'lesson', revision, relative});
      window.cut = () => onLiveEvent({type:'order_updated', order:{phase:'paused'}});
      window.cue = () => bodyTrack.at(performance.now());
    }""")
    for i, position in enumerate([[-1.8, -1], [1.5, 1.3], [0.69, 0.48], [0.38, 0.67]]):
        page.evaluate("([id, p])=>aim(id,p)", [i + 1, position])
        page.wait_for_function("cue().cue === 'show'")
        page.wait_for_timeout(1000)
        assert page.evaluate("cue().side") == [-1, 1, 1, -1][i]
        assert page.locator(".stage.tucked").count() == int(i > 1)
        if i > 1:
            assert page.locator(".cmp").evaluate("e => getComputedStyle(e).pointerEvents") == 'none'
            bounds = canvas.bounding_box()
            assert bounds and not (bounds["x"] <= 560 * position[0] <= bounds["x"] + bounds["width"])
        page.screenshot(path=OUTPUT / f"guide-{i}.png")
        if i % 2:
            page.evaluate("cut()")
        else:
            page.evaluate("id=>aim(id,null)", i + 1)
        page.wait_for_function("!document.querySelector('.stage.tucked')")
        page.evaluate("([id,p])=>aim(id,p)", [i + 1, position])
        assert page.evaluate("cue().cue !== 'show'")
    page.close()
    print("Desktop guide, both hands, overlap, revision replay and pause passed")
    page = browser.new_page(viewport={"width": 985, "height": 715})
    page.on("pageerror", lambda error: errors.append(str(error)))
    page.goto(url + "?mock=chat&lesson&lang=ru&window")
    page.locator(".girlbox canvas[data-ready=yes]").wait_for(timeout=45000)
    page.locator('[data-mic-target]').wait_for()
    page.evaluate("""async () => {
      const { bodyTrack } = await import('/src/lib/model/live.svelte.ts');
      window.cue = () => bodyTrack.at(performance.now());
      // On a cold start the initial guide may have expired while the
      // avatar was loading. Ask for a fresh lesson through the mock bridge
      // in that case. Never reset the clock on the expired gesture.
      if (cue().cue !== 'show' || cue().elapsed > 0.75) {
        await window.__TAURI_INTERNALS__.invoke('mic_preference',{action:'explain'});
      }
    }""")
    page.wait_for_function("cue().cue === 'show' && cue().side === 1", timeout=3600)
    page.wait_for_function("cue().cue === 'show' && cue().elapsed >= 0.96 && cue().elapsed < 1.58", timeout=2300)
    assert page.evaluate("cue().cue === 'show'"), "An unrelated mock event interrupted the actual guide"
    # Inspect the painted pixels, including any clipped by the column.
    hand_gap = page.locator(".girlbox canvas[data-ready=yes]").evaluate("""canvas => {
        const box = canvas.getBoundingClientRect();
        const frame = canvas.closest('.stagecol').getBoundingClientRect();
        const {width: w, height: h} = canvas;
        const pixels = canvas.getContext('2d').getImageData(0,0,w,h).data;
        let right = 0;
        for (let y = 0; y < h; y++) {
          for (let x = w-1; x > right; x--) {
            if (pixels[4*(y*w+x)+3] > 128) { right = x; break; }
          }
        }
        return frame.right - (box.left + box.width*right/w);
    }""")
    page.screenshot(path=OUTPUT / "mic-guide.png")
    assert 0 < hand_gap < 27, hand_gap
    page.locator("[data-mic-target]").click()
    page.locator('[data-mic-lesson="ready"]').wait_for()
    assert page.evaluate("cue().cue !== 'show'")
    assert not errors, errors
    print("Embedded figure points to USB Audio and releases on manual choice")
    page.close()


if __name__ == "__main__":
    main(check)
