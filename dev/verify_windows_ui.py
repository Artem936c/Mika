"""Load the four production views from the packaged EXE, with a local IPC stub."""
from argparse import ArgumentParser
from pathlib import Path
import os
import shutil
import subprocess
from tempfile import TemporaryDirectory
from urllib.parse import urlsplit

from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parents[1]
ORIGIN = "http://127.0.0.1:39137"
# No listeners, native input, secrets, messages or network connections. Real
# Windows startup and the native event bridge need a separate device pass.
STUB = """
window.commands = [];
window.__TAURI_INTERNALS__ = {
  transformCallback: () => 1,
  unregisterCallback: () => {},
  invoke: async (name, args) => {
    window.commands.push(name);
    switch (name) {
      case 'get_language': return 'ru';
      case 'get_theme': return {theme: 'violet', accent: ''};
      case 'get_state': return 'idle';
      case 'get_emotion': return 'neutral';
      case 'get_ui_settings': return {
        name: 'Мика', onboarded: false, avatar_in_island: true, avatar_on_desktop: true,
        windowed: false, speak_replies: false, screen_enabled: false,
        web_enabled: false, microphone_enabled: false
      };
      case 'get_llm_settings':
        return {kind: 'openai', base_url: '', default_base_url: '', model: '', has_key: false};
      case 'get_media_providers':
        return {vision_model: '', image_base_url: '', image_model: '', has_image_key: false};
      case 'active_orders':
      case 'list_attachments':
      case 'get_history':
      case 'bg_jobs_list': return [];
      case 'plugin:event|listen': return 1;
      default: return null;
    }
  }
};
"""


def exercise(browser, root):
    paths = {"/" + p.relative_to(root).as_posix(): p for p in root.rglob("*") if p.is_file()}
    errors = []

    def respond(route):
        url = route.request.url
        path = paths.get(urlsplit(url).path)
        if path and url.startswith(ORIGIN + "/"):
            route.fulfill(path=path, content_type={".js": "text/javascript", ".css": "text/css"}.get(path.suffix))
        else:
            errors.append(url[:100])
            route.abort()

    context = browser.new_context(viewport={"width": 1024, "height": 752}, service_workers="block")
    context.route("**/*", respond)
    context.add_init_script(STUB)
    for view, selector in (("", ".wel"), ("avatar", 'canvas[data-mika-figure][data-ready="yes"]'),
                           ("target", ".frame"), ("control-lab", "main[data-phase=idle]")):
        page = context.new_page()
        page.set_default_timeout(11000)
        page.on("pageerror", lambda error: errors.append(str(error)))
        # Production must ignore the development-only scenario switch.
        page.goto(f"{ORIGIN}/index.html?view={view}&mock=control")
        page.locator(selector).wait_for(state="attached")
        if not view:
            page.get_by_role("button", name="Начать без ключа").click()
            page.locator(".cbar").wait_for()
            assert "тише" in page.locator(".setup").inner_text()
            assert "set_cloud_access" in page.evaluate("window.commands")
        elif view == "target":
            assert page.locator(selector).evaluate("el => getComputedStyle(el).pointerEvents === 'none'")
        elif view == "control-lab":
            page.get_by_role("button", name="Пролистай список").wait_for()
        assert "get_language" in page.evaluate("window.commands")
        assert not errors, (errors, page.evaluate("window.commands"))
        print(f"Production UI loaded: {view or 'island'}")
        page.close()
    context.close()


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("release", type=Path, help="Release directory with mika-gui.d and build outputs")
    parser.add_argument("--exe", type=Path, help="Optional executable from the unpacked ZIP")
    args = parser.parse_args()
    release = args.release.resolve()
    exe = args.exe.resolve() if args.exe else release / "mika-gui.exe"
    with TemporaryDirectory() as temp:
        dest = Path(temp) / "ui"
        subprocess.run(["node", "dev/embedded.cjs", release, exe, dest], cwd=ROOT, check=True)
        with sync_playwright() as pw:
            browser = pw.chromium.launch(headless=True, executable_path=os.getenv("MIKA_BROWSER") or shutil.which("chromium"))
            try:
                exercise(browser, dest)
            finally:
                browser.close()


if __name__ == "__main__":
    main()
