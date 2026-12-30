"""A repeatable local render count. Browser figures are not Windows power metrics."""
from figure_check import main


def check(browser, url):
    page = browser.new_page(viewport={"width": 560, "height": 470})
    page.add_init_script("""(() => {
        const clear = CanvasRenderingContext2D.prototype.clearRect;
        window.draws = 0;
        CanvasRenderingContext2D.prototype.clearRect = function(...args) {
          if (this.canvas.hasAttribute("data-mika-figure")) window.draws++;
          return clear.apply(this,args);
        };
    })()""")
    page.goto(url+"?view=avatar&mock=idle")
    page.locator("canvas[data-ready=yes]").wait_for(timeout=45000)
    page.evaluate("""async () => {
        const {onLiveEvent, bodyTrack} = await import('/src/lib/model/live.svelte.ts');
        const {onVoiceEvent} = await import('/src/lib/model/voice.svelte.ts');
        window.signal = e => {onLiveEvent(e);onVoiceEvent(e)};
        window.which = () => bodyTrack.at(performance.now()).cue;
        window.hidden = b => {
          Object.defineProperty(document,'hidden',{configurable:true, value:b});
          document.dispatchEvent(new Event('visibilitychange'));
        };
    }""")
    metrics = page.context.new_cdp_session(page)
    metrics.send("Performance.enable")

    def measure(stage):
        def sample():
            data = metrics.send("Performance.getMetrics")["metrics"]
            return {e["name"]: e["value"] for e in data}
        page.wait_for_timeout(220)
        start, start_n = sample(), page.evaluate("window.draws")
        page.wait_for_timeout(2200)
        stop, n = sample(), page.evaluate("window.draws") - start_n
        dt = stop["Timestamp"] - start["Timestamp"]
        script = 1000 * (stop["ScriptDuration"] - start["ScriptDuration"])/dt
        print(f"{stage}: {n} draws in {dt:.2f}s, {n/dt:.1f} fps, JS {script:.1f} ms/s")
        if stage in ("hidden","static"):
            assert n == 0
        else:
            assert 0 < n/dt <= 32
    measure("idle")
    page.evaluate("""signal({type:'voice_phrase',text:'Я нашла нужную настройку.', levels:Array(180).fill(192), frame_ms:20})""")
    measure("speech")
    page.evaluate("signal({type:'voice_quiet'});hidden(true);signal({type:'avatar_gesture',name:'wave'})")
    measure("hidden")
    page.evaluate("hidden(false)")
    page.wait_for_timeout(100)
    assert page.evaluate("which() !== 'wave'")
    measure("returned")
    page.emulate_media(reduced_motion="reduce")
    measure("static")
    page.close()


if __name__ == "__main__":
    main(check)
