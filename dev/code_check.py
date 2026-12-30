"""Exercise the real Svelte panels, optional offline reports and the Web example in Chromium."""
import json
import os
from pathlib import Path
from code_evidence import HOLD, LANGUAGES, TEMPLATES, check_inputs, verified
from figure_check import ROOT, OUTPUT, main


def webpage(browser, url):
    data = check_inputs()
    fixed = (TEMPLATES / "gesture.mjs").read_text(encoding="utf8")
    buggy = fixed.replace("    if (held) continue;\n", "", 1)
    assert fixed != buggy
    for name, module in [("before", buggy), ("after", fixed)]:
        page = browser.new_page(viewport={"width": 570, "height": 400})
        page.set_default_timeout(9000)
        base = url + "recordings/"
        page.route(base + "index.html", lambda route: route.fulfill(
            content_type="text/html", body=(TEMPLATES / "index.html").read_text(encoding="utf8")))
        page.route(base + "gesture.mjs", lambda route: route.fulfill(
            content_type="text/javascript", body=module))
        page.goto(base + "index.html")
        page.locator("input").press("Enter")
        page.get_by_text("65 ms" if name == "before" else "No signal", exact=True).wait_for()
        rows = data[:48] if name == "before" else data
        actual = page.evaluate("""async rows => {
            const {firstStop} = await import('./gesture.mjs');
            return rows.map(([,recording]) => firstStop(recording));
        }""", rows)
        assert actual == [65 if case == HOLD and name == "before" else expected for case, _, expected in rows]
        page.screenshot(path=OUTPUT / f"web-{name}.png")
        page.locator("input").fill("D0 U40 D175 U230")
        page.get_by_role("button").click()
        page.get_by_text("175 ms", exact=True).wait_for()
        page.close()


def layout(panel):
    assert panel.evaluate("""el => {
        const box = el.getBoundingClientRect(), root = el.closest('.page').getBoundingClientRect();
        return box.left > 0 && box.right < innerWidth && box.bottom <= root.bottom+1 &&
            el.scrollWidth <= el.clientWidth+1;
    }"""), "Layout exceeds the settings panel"


def exercise(browser, url):
    webpage(browser, url)
    reports = os.environ.get("MIKA_TEST_CODE_EVIDENCE")
    rows = verified(Path(reports)) if reports else []
    errors = []

    def visit(lang="ru", width=1060, params=""):
        messages = json.loads((ROOT / f"frontend/src/locales/{lang}.json").read_text(encoding="utf8"))
        page = browser.new_page(viewport={"width":width,"height":740}, reduced_motion="reduce")
        page.set_default_timeout(12000)
        page.on("pageerror", lambda e: errors.append(str(e)))
        page.goto(url+f"?mock=settings&page=project&lang={lang}"+params)
        panel = page.locator(".project-scope")
        panel.wait_for(timeout=65000)
        page.evaluate("""() => {
            const api = window.__TAURI_INTERNALS__, call = api.invoke.bind(api);
            window.submissions = 0;
            api.invoke = async (cmd, data, ...args) => {
                const reply = await call(cmd,data,...args);
                if (cmd === 'project_checks') {
                    if (data.request.action === 'begin') window.submissions++;
                    if (data.request.action === 'status' && reply && window.report &&
                        reply.verdict==='verified' && window.report.language===reply.language) {
                        return {...window.report, job:reply.job, task_id:reply.task_id, epoch:reply.epoch,
                             profile:reply.profile, run:reply.run};
                    }
                }
                return reply;
            };
        }""")
        return page, panel, messages

    def begin(panel, language="rust"):
        panel.locator(".exercise select").select_option(language)
        panel.locator(".exercise .bt").click()
        checks = panel.locator("[data-code-checks]")
        checks.wait_for()
        return checks

    def allow(checks):
        assert checks.locator(".start").is_disabled()
        checks.get_by_role("checkbox").check()
        checks.locator(".start").click()

    for lang, width in [("ru", 760), ("en", 1060)]:
        page, panel, msg = visit(lang, width)
        assert set(panel.locator(".exercise option").evaluate_all("el=>el.map(e=>e.value)")) == LANGUAGES
        page.screenshot(path=OUTPUT / f"code-start-{lang}.png")
        checks = begin(panel)
        checks.locator(".start").wait_for()
        layout(checks)
        page.screenshot(path=OUTPUT / f"code-plan-{lang}.png")
        assert checks.evaluate("el=>el.querySelector('.start').getBoundingClientRect().bottom<=el.getBoundingClientRect().bottom"), "Confirmation starts below the fold"
        checks.locator("details").last.locator("summary").click()
        assert "hold_is_not_double" in checks.inner_text()
        checks.locator("details").last.locator("summary").click()
        assert page.evaluate("window.submissions") == 0
        allow(checks)
        checks.get_by_text(msg["code.verdict.verified"], exact=True).wait_for()
        layout(checks)
        assert page.evaluate("window.submissions") == 1
        review = panel.locator("[data-review]")
        stages = review.locator(".stages button")
        assert stages.count() == 4
        assert ["".join(t.split()) for t in stages.locator("b").all_inner_texts()] == ["47/48","1/1","48/48","4/4"]
        page.screenshot(path=OUTPUT / f"code-result-{lang}.png")
        diff = panel.locator("[data-read-only-diff]")
        assert "if self.held {" in diff.inner_text()
        assert not diff.locator("input,textarea,[contenteditable=true],button").count()
        diff.scroll_into_view_if_needed()
        page.screenshot(path=OUTPUT / f"code-diff-{lang}.png")
        stages.first.click()
        review.get_by_role("button",name=msg["code.errors"],exact=True).press("Enter")
        assert review.locator(".list button").count() == 1
        assert HOLD in review.locator(".list").inner_text()
        assert "D0 D65 D120 U400" in review.locator(".detail").inner_text()
        review.locator(".detail").scroll_into_view_if_needed()
        page.screenshot(path=OUTPUT / f"code-case-{lang}.png")
        stages.nth(2).click()
        review.get_by_text(msg["code.no_errors"],exact=True).wait_for()
        review.get_by_role("button",name=msg["code.all"],exact=True).click()
        assert review.locator(".list button").count() == 48
        review.get_by_role("button",name=msg["code.log"],exact=True).click()
        review.locator("select").select_option(index=1)
        assert "--offline" in review.locator("pre").inner_text()
        assert page.evaluate("window.submissions") == 1
        page.locator("nav").get_by_role("button",name=msg["settings.page.general"],exact=True).click()
        assert not page.locator("[data-code-checks]").count()
        assert page.evaluate("""async () => {
            const {routeProjectJob} = await import('/src/lib/code/session.ts');
            return !routeProjectJob(2222) && routeProjectJob(221,true);
        }""")
        page.locator("nav").get_by_role("button",name=msg["settings.page.project"],exact=True).click()
        checks.get_by_text(msg["code.verdict.verified"],exact=True).wait_for()
        assert page.evaluate("window.submissions") == 1
        assert review.locator(".list button").count() == 1
        assert page.evaluate("""async () => {
            const {isProjectJob,routeProjectJob} = await import('/src/lib/code/session.ts');
            return isProjectJob(221) && routeProjectJob(221,false);
        }""")
        assert review.locator(".list button").count() == 48
        checks.get_by_role("button",name=msg["code.repeat"],exact=True).click()
        assert not checks.get_by_role("checkbox").is_checked()
        panel.get_by_role("button",name=msg["project.close"],exact=True).click()
        panel.locator(".exercise").wait_for()
        assert not panel.locator("[data-review]").count()
        page.close()

    for flag, key in [("checkmissing","project.missing_runtime"),("checkskip","code.verdict.incomplete"),
                      ("checktruncated","code.verdict.incomplete"),("checkchanged","code.verdict.changed"),
                      ("checklost","code.disconnected"),("checkmismatch","code.disconnected"),
                      ("checkslow","code.verdict.cancelled")]:
        page, panel, msg = visit(params="&"+flag)
        checks = begin(panel)
        if flag=="checklost":
            # Hold the recovered reply until we inspect the disconnected state.
            # Otherwise its 400 ms window can expire between two browser polls.
            page.evaluate("""() => {
                const api=window.__TAURI_INTERNALS__, call=api.invoke.bind(api);
                const recovery=new Promise(resolve=>window.releaseRecovery=resolve);
                api.invoke=async(cmd,data,...args)=>{
                    const reply=await call(cmd,data,...args);
                    if(cmd==='project_checks' && data.request.action==='status' && reply?.verdict==='verified')
                        await recovery;
                    return reply;
                };
            }""")
        if flag != "checkmissing":
            allow(checks)
        if flag=="checkslow":
            checks.get_by_role("button",name=msg["code.stop"],exact=True).click()
        checks.get_by_text(msg[key],exact=True).wait_for()
        assert not checks.locator(".outcome.good").count()
        if flag=="checklost":
            page.evaluate("window.releaseRecovery()")
            checks.get_by_text(msg["code.verdict.verified"],exact=True).wait_for()
        if flag=="checkmismatch":
            checks.get_by_role("button",name=msg["code.stop"],exact=True).click()
            checks.get_by_text(msg["code.verdict.cancelled"],exact=True).wait_for()
        page.close()

    page, panel, msg = visit("en")
    panel.get_by_role("button",name=msg["project.choose"],exact=True).click()
    panel.get_by_role("button",name=msg["code.checks"],exact=True).click()
    panel.get_by_text(msg["project.untrusted"],exact=True).wait_for()
    panel.locator("[data-inspection]").wait_for()
    assert not panel.locator(".start").count()
    assert not panel.locator(".permit").count()
    assert page.evaluate("window.submissions") == 0
    page.close()

    if rows:
        page, panel, msg = visit("en")
        for row in rows:
            page.evaluate("v=>window.report=v", row)
            checks = begin(panel, row["language"])
            allow(checks)
            checks.get_by_text(msg["code.verdict.verified"],exact=True).wait_for()
            assert row["diff"]["path"] in checks.inner_text()
            assert row["diff"]["added"][0].strip() in checks.locator(".addition").first.inner_text()
            layout(checks)
            panel.get_by_role("button",name=msg["project.close"],exact=True).click()
        assert page.evaluate("window.submissions") == len(rows)
        page.close()
    assert not errors, errors
    print("Code panels, two languages, approval, navigation, stop, stale and incomplete results, Web in Chromium,"
          f" {len(rows)} real local reports passed")


if __name__ == "__main__":
    main(exercise)
