"""Check call privacy independently of motion preferences, using local mock events."""
from figure_check import OUTPUT, main


def check(browser, url):
    page = browser.new_page(viewport={"width": 560, "height": 470}, reduced_motion="reduce")
    page.set_default_timeout(30000)
    errors = []
    page.on("pageerror", lambda error: errors.append(str(error)))
    page.goto(url + "?view=avatar&mock=idle&quiet", timeout=60000)
    canvas = page.locator("canvas[data-mika-figure][data-ready=yes]")
    canvas.wait_for(timeout=60000)
    page.evaluate("""async () => {
      const {invoke} = window.__TAURI_INTERNALS__;
      const {voice, currentPhrase, mouthNow, talkingNow} = await import('/src/lib/model/voice.svelte.ts');
      const {bodyTrack} = await import('/src/lib/model/live.svelte.ts');
      const {model} = await import('/src/lib/model/state.svelte.ts');
      const emit = (payload, event = 'mika://event') => invoke('plugin:event|emit', {event, payload});
      let serial = 90;
      window.profile = async action => {
        await invoke('mic_preference', {action});
        await emit({action:'settings_changed', key:'places'}, 'mika://ui');
      };
      window.say = (delay = 0) => emit({
        type:'voice_phrase', serial:++serial, text:'Тест', frame_ms:20, played_ms:delay,
        levels:Array(600).fill(220),
      });
      window.guide = revision => emit({type:'body_target', source:'lesson', revision, side:1, pitch:0});
      window.guideState = () => bodyTrack.at(performance.now()).cue;
      window.onCall = () => voice.onCall;
      window.silent = () => currentPhrase() === null && mouthNow(performance.now()) === null &&
        !voice.playing && !talkingNow(true);
      window.motion = () => model.look.motion_percent;
      // Check the real canvas, not just the controller's target.
      window.hasFinger = () => {
        const cv = document.querySelector('canvas[data-mika-figure]');
        const edge = Math.floor(cv.width * 0.94);
        const px = cv.getContext('2d').getImageData(edge, 0, cv.width - edge, cv.height).data;
        for (let i = 0; i < px.length; i += 4)
          if (px[i] > 198 && px[i+1] > 151 && px[i] - px[i+2] > 6 && px[i+3] > 180) return true;
        return false;
      };
    }""")
    page.wait_for_function("onCall() && motion() > 0")
    original = page.evaluate("motion()")
    before = canvas.evaluate("c=>c.toDataURL()")
    page.evaluate("say()")
    page.evaluate("guide(1)")
    page.wait_for_timeout(540)
    assert page.evaluate("silent() && !hasFinger()"), "Sound or a hand leaked into reduced motion"
    assert canvas.evaluate("c=>c.toDataURL()") == before
    page.emulate_media(reduced_motion="no-preference")
    page.wait_for_function("guideState() !== 'show'")
    page.evaluate("guide(2)")
    page.wait_for_function("guideState() === 'show' && hasFinger()")
    assert page.evaluate("silent() && onCall()")
    page.screenshot(path=OUTPUT / "quiet-guide.png")
    page.emulate_media(reduced_motion="reduce")
    page.wait_for_function("!hasFinger()")
    still = canvas.evaluate("c=>c.toDataURL()")
    page.evaluate("profile('resume')")
    page.wait_for_function("!onCall()")
    page.evaluate("say(5000)")
    assert page.evaluate("silent()"), "Old phrase resumed across the call boundary"
    page.evaluate("say()")
    page.wait_for_function("!silent()")
    assert canvas.evaluate("c=>c.toDataURL()") == still
    page.evaluate("profile('quiet')")
    page.wait_for_function("onCall() && silent()")
    page.emulate_media(reduced_motion="no-preference")
    page.wait_for_timeout(450)
    assert page.evaluate("guideState() !== 'show' && !hasFinger() && silent()")
    assert page.evaluate("motion()") == original
    assert not errors, errors
    page.close()
    print("Call entry, startup, resume, stale speech, silent pointing and reduced motion passed")


if __name__ == "__main__":
    main(check)
