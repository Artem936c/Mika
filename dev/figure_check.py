"""Headless smoke test of the real Svelte avatar using the app's own mock bridge."""
import argparse
import json
import os
from pathlib import Path
import shutil
import socket
import subprocess
from time import monotonic, sleep
from urllib.request import urlopen
from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parents[1]
FRONT = ROOT / "frontend"
APP_VERSION = json.loads((ROOT / "crates/mika-gui/tauri.conf.json").read_text(encoding="utf8"))["version"]
OUTPUT = Path(os.environ.get("MIKA_FIGURE_OUTPUT", ROOT / "target/figure-checks"))
OUTPUT.mkdir(exist_ok=True, parents=True)


def hold_reply(page, command):
    """Delay one mock operation so cancellation always precedes its reply."""
    page.evaluate("""name => {
        const api=window.__TAURI_INTERNALS__, invoke=api.invoke.bind(api);
        const gate=new Promise(resolve=>window.finishOperation=resolve);
        api.invoke=async(cmd,...args)=>{
            const result=await invoke(cmd,...args);
            if(cmd===name) {
                await gate;
                window.operationReturned=true;
            }
            return result;
        };
    }""", command)


def release_reply(page):
    page.evaluate("window.finishOperation()")
    page.wait_for_function("window.operationReturned === true")
    page.evaluate("new Promise(resolve=>requestAnimationFrame(()=>resolve(true)))")


def exercise(browser, url):
    for scale in (1, 1.25, 1.5, 2):
        page = browser.new_page(viewport={"width": 560, "height": 470}, device_scale_factor=scale)
        # Cold Vite and a simulated VRM failure can take longer than the
        # gesture itself. Start timing each action only after first paint.
        page.set_default_timeout(45000)
        errors = []
        page.on("pageerror", lambda e: errors.append(str(e)))
        page.goto(url + "?view=avatar&mock=idle")
        page.locator(".cmp .avatar").wait_for()
        canvas = page.locator("canvas[data-mika-figure]")
        assert canvas.count() == 1, "The desktop view still uses a flat frame"
        page.wait_for_function("""() => document.querySelector('canvas[data-mika-figure]')?.dataset.ready === 'yes'""")
        assert canvas.evaluate("c => c.width >= c.clientWidth * devicePixelRatio - 1")
        page.wait_for_timeout(850)
        page.screenshot(path=OUTPUT / f"rest-{scale}.png", animations="disabled")
        page.evaluate("""async () => {
            const {onLiveEvent} = await import('/src/lib/model/live.svelte.ts');
            window.cueMika = onLiveEvent;
            onLiveEvent({type:'avatar_gesture',name:'wave'});
        }""")
        page.wait_for_timeout(1050)
        page.screenshot(path=OUTPUT / f"wave-{scale}.png", animations="disabled")
        page.evaluate("cueMika({type:'order_updated',order:{phase:'stopped'}})")
        page.wait_for_timeout(1000)
        page.emulate_media(reduced_motion="reduce")
        page.wait_for_timeout(200)
        parts = page.evaluate("""async () => {
            const {hitFigure} = await import('/src/lib/model/figurePaint.ts');
            const host = document.querySelector('.cmp'), rect = host.getBoundingClientRect();
            return [[300,160],[440,638],[212,481],[56,10]].map(([x,y]) =>
              hitFigure(host,rect.left+rect.width*x/600,rect.top+rect.height*y/800));
        }""")
        assert parts == ["face", "hand", None, None], parts
        before = canvas.evaluate("c => c.toDataURL()")
        page.evaluate("cueMika({type:'avatar_gesture',name:'wave'})")
        page.wait_for_timeout(850)
        assert canvas.evaluate("c => c.toDataURL()") == before, "Reduced motion still animates"
        assert not errors, errors
        if scale in (1, 2):
            page.set_viewport_size({"width": 1080, "height": 850})
            page.goto(url + "?mock=settings&page=persona&model")
            page.wait_for_function("""async () => {
                const {model} = await import('/src/lib/model/state.svelte.ts');
                return !!model.id && !!model.failed;
            }""")
            page.locator('.pers .girlbox canvas[data-ready=yes]').wait_for()
            assert page.locator('.prev').first.evaluate("""box => {
                const prev = box.getBoundingClientRect(), frame = box.querySelector('canvas').getBoundingClientRect();
                return frame.top >= prev.top;
            }"""), "Clipped hair in the emotion picker"
            faces = page.locator('.emos button')
            assert faces.count() == 10
            renders = set()
            for index in range(10):
                faces.nth(index).click()
                page.wait_for_timeout(60)
                assert "on" in faces.nth(index).get_attribute("class").split()
                url_frame = faces.nth(index).locator('img.frame').get_attribute('src')
                assert url_frame.endswith(".webp")
                renders.add(canvas.first.evaluate("c => c.toDataURL()"))
            assert len(renders) == 10, "Some emotions are identical"
            page.locator('.pers .left').first.screenshot(path=OUTPUT / f"faces-{scale}.png", animations="disabled")
            page.goto(url + "?mock=chat")
            page.locator('.girlbox canvas[data-ready=yes]').wait_for()
            page.locator('.stagecol').first.screenshot(path=OUTPUT / f"chat-{scale}.png", animations="disabled")
            page.goto(url + "?mock=idle")
            page.locator('.avatar.head').first.wait_for()
            assert canvas.count() == 0
            page.set_viewport_size({"width": 560, "height": 470})
            page.add_init_script("""const original = HTMLCanvasElement.prototype.getContext;
                HTMLCanvasElement.prototype.getContext = function(...args) {
                    return this.hasAttribute("data-mika-figure") ? null : original.apply(this, args);
                };""")
            page.goto(url + "?view=avatar&mock=idle")
            page.locator('img.rest').wait_for()
            page.wait_for_timeout(850)
            assert page.locator('img.rest').evaluate("i => i.complete && i.naturalWidth > 0")
            page.screenshot(path=OUTPUT / f"fallback-{scale}.png", animations="disabled")
            assert page.evaluate("""async () => {
                const {hitFigure} = await import('/src/lib/model/figurePaint.ts');
                const host = document.querySelector('.cmp'), rect = host.getBoundingClientRect();
                return hitFigure(host,rect.left+rect.width*0.5,rect.top+rect.height*0.2) === 'face'
                    && hitFigure(host,rect.left+rect.width*0.01,rect.top+rect.height*0.01) === null;
            }"""), "Hit testing failed for the fallback"
            assert not errors, errors
        page.close()
    print("Desktop 100/125/150/200%, head, chat, 10 expressions, broken VRM and no canvas passed")


def hands(browser, url):
    """Check rendered finger transitions, joints and interrupt recovery."""
    page = browser.new_page(viewport={"width": 1500, "height": 1060})
    page.set_default_timeout(60000)
    errors = []
    page.on("pageerror", lambda error: errors.append(str(error)))
    try:
        page.goto(url + "src/dev/character-fixture.html", timeout=90000)
        page.wait_for_function("document.body.dataset.ready === 'yes'")
        stats = page.evaluate(Path(__file__).with_name("figure_hands.js").read_text(encoding="utf8"))
        (OUTPUT / "hands.json").write_text(json.dumps(stats, indent=2), encoding="utf8")
        for name in ("poses", "close", "stances", "elbows", "wrists", "release", "turns", "clap", "fingers"):
            page.evaluate("name=>window.reviewHands(name)", name)
            page.locator("#hand-plate").screenshot(path=OUTPUT / (name + ".jpg"), type="jpeg", quality=94)
        print("Rendered arms", stats)
        assert stats["frames"] >= 190 and not stats["gaps"] and not stats["cuffs"], stats
        assert stats["maxChange"] < 0.045, stats
        assert max(stats["release30"].values()) < 1140, stats
        assert stats["fingers"] == {"wave": [4, 4], "show": [1, 1], "peace": [2, 2]}, stats
        hits = stats["hits"]
        assert hits["wrist"] == hits["tip"] == hits["index"] == "hand", stats
        assert hits["cheek"] == hits["chin"] == "face" and hits["gap"] != "hand", stats
        assert not errors, errors
    finally:
        page.close()


def main(run=exercise):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    url = f"http://127.0.0.1:{port}/"
    with (OUTPUT / "vite.log").open("w", encoding="utf8") as log:
        server = subprocess.Popen(
            ["node", "node_modules/vite/bin/vite.js", "--host", "127.0.0.1", "--port", str(port), "--strictPort"],
            cwd=FRONT, stdout=log, stderr=log)
        try:
            until = monotonic() + 25
            while True:
                try:
                    with urlopen(url, timeout=2):
                        break
                except OSError:
                    if server.poll() is not None or monotonic() > until:
                        raise
                    sleep(0.1)
            with sync_playwright() as pw:
                browser = pw.chromium.launch(headless=True, executable_path=os.getenv("MIKA_BROWSER") or shutil.which("chromium"))
                try:
                    run(browser, url)
                finally:
                    browser.close()
        finally:
            server.terminate()
            server.wait(timeout=10)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--hands", action="store_true", help="Render the arm and hand inspection plates")
    main(hands if parser.parse_args().hands else exercise)
