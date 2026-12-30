"""Use both versions of our test skeleton. No files are installed as user models."""
from pathlib import Path
import shutil
import subprocess
import tempfile

from figure_check import FRONT, OUTPUT, main


def sample(version):
    with tempfile.TemporaryDirectory() as work:
        src = FRONT / "src/dev/make-sample-vrm.mjs"
        script = Path(work) / src.name
        shutil.copyfile(src, script)
        subprocess.run(["node", str(script), version], check=True)
        return (Path(work) / "sample.vrm").read_bytes()


def check(browser, url):
    for version in ("1", "0"):
        model = sample(version)
        page = browser.new_page(viewport={"width": 560, "height": 470})
        page.route("**/src/dev/lab.vrm", lambda route: route.fulfill(body=model, content_type="model/gltf-binary"))
        page.set_default_timeout(9000)
        errors = []
        page.on("pageerror", lambda error: errors.append(str(error)))
        page.on("console", lambda entry: print(entry.text[:200]) if 'failed' in entry.text else None)
        page.goto(url + "?view=avatar&mock=idle&vrm=lab&pose=auto")
        page.wait_for_function("!!window.mikaScene?.input.track", timeout=50000)
        page.evaluate("""async () => {
            const live = await import('/src/lib/model/live.svelte.ts');
            window.cueMika = live.onLiveEvent;
            window.scene = window.mikaScene;
            window.preview = () => scene.input.track.at(performance.now()).cue;
            window.park = () => scene.set({...scene.input, windowShown:false});
            window.resume = () => scene.set({...scene.input, windowShown:true});
        }""")
        assert page.evaluate("scene.sign") == (1 if version == '1' else -1)
        page.evaluate("""cueMika({type:'body_target', source:'grid', revision:1, side:1,pitch:-0.6})""")
        page.wait_for_function("scene.body.leftUpperArm[2] > -46")
        assert page.evaluate("scene.body.rightUpperArm[2] > 60")
        page.screenshot(path=OUTPUT / f"vrm-{version}-point.png")
        extent = page.evaluate("""() => {
          const hand = scene.bones.leftHand;
          const p = hand.getWorldPosition(hand.position.clone()).project(scene.camera);
          const box = scene.canvas.getBoundingClientRect();
          return {x:p.x, edge:box.x+(1+p.x)*box.width/2};
        }""")
        assert 0.12 < extent["x"] < 0.83 and extent["edge"] < 520, extent
        page.evaluate("""cueMika({type:'order_updated', order:{phase:'paused'}})""")
        page.wait_for_function("!scene.release && scene.body.leftUpperArm[2] < -54")
        assert page.evaluate("""async () => {
            let resolve, count=0;
            const load=scene.loadClip, play=scene.startClip;
            scene.loadClip = () => new Promise(r=>resolve=r);
            scene.startClip = () => {count++};
            scene.perform({name:'clip',motion:'example'});
            park();
            resolve({});
            await Promise.resolve();
            scene.loadClip=load;
            scene.startClip=play;
            return !count && !scene.raf;
        }""")
        page.evaluate("cueMika({type:'avatar_gesture',name:'wave'})")
        page.wait_for_timeout(330)
        assert page.evaluate("!scene.raf && !scene.moves.length")
        page.evaluate("resume()")
        page.wait_for_function("scene.raf > 0")
        assert page.evaluate("!scene.moves.length && preview() !== 'wave'")
        page.emulate_media(reduced_motion="reduce")
        page.wait_for_function("scene.input.still && !scene.raf")
        page.evaluate("cueMika({type:'avatar_gesture',name:'wave'})")
        assert page.evaluate("!scene.moves.length && !scene.raf")
        page.emulate_media(reduced_motion="no-preference")
        page.wait_for_function("!scene.input.still && scene.raf > 0")
        assert page.evaluate("!scene.moves.length")
        assert not errors, errors
        print("VRM", version, "guide, interruption, discarded late clip, hidden, system limit passed")
        page.close()


if __name__ == "__main__":
    main(check)
