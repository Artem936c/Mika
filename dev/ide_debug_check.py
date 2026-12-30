"""The owner approves a known child and a single step in separate clicks."""
from figure_check import OUTPUT, main

MOCK = """
() => {
  const api = window.__TAURI_INTERNALS__;
  const invoke = api.invoke.bind(api);
  const doc = {
    identity:{product:'vscode',window:'41d701aa',pid:310},
    version:3,dirty:false,selection:[0,20],
    features:{reveal:true,diagnostics:false,debug:false,tests:false,edit:true}
  };
  const view = {
    document:doc, selected:'function firstStop()', truncated:false,
    line:1, line_count:11, diagnostics:[], tests:[], proposal:null, debug_possible:true,
  };
  const status = () => structuredClone({phase:'active', view, reason:null});
  window.debugOps = [];
  const point = line => ({
    frames:[{name:'firstStop',source:'gesture',line},{name:'runGesture',source:'driver',line:24}],
    locals:{event:'D65',previous:0,held:true,ms:line===8?65:null}
  });
  api.invoke = async (name,args) => {
    if (name==='review_project') {
      const report=structuredClone(await invoke(name,args));
      report.files[0].path='gesture.mjs';
      return report;
    }
    if (!name.startsWith('ide_')) return invoke(name,args);
    if (name==='ide_connect') return {code:'1234-pair',id:'pair'};
    if (name==='ide_status') return status();
    if (name==='ide_disconnect') return true;
    if (name!=='ide_action') throw Error('unexpected command');
    const action=args.action;
    window.debugOps.push(action);
    if(action.kind==='prepare_debug'){
      view.debug = {id:'ticket',phase:'ready',pid:null,hit:null,after:null,direction:null,
        removed:false,exit:null,
        launch:{program:'C:/tools/<script>Node</script>/node.exe',sha256:'d'.repeat(64),build:'v24.22.3',
          driver:'b'.repeat(64),module:'a'.repeat(64),job:23,bound:7}};
    } else {
      if (action.id!=='ticket') throw Error('bad ticket');
      if (action.kind==='start_debug') Object.assign(view.debug,{phase:'paused',pid:456,hit:point(7)});
      else if (action.kind==='step_debug') Object.assign(view.debug,{
        phase:'done',removed:true,exit:0,direction:action.step,after:point(8)});
      else if (action.kind==='stop_debug') view.debug.phase='stopped';
      else throw Error('unexpected action');
    }
    return {status:status(),report:null};
  };
}
"""


def exercise(browser, url):
    for width in (1060, 760):
        page = browser.new_page(viewport={"width": width, "height": 740}, reduced_motion="reduce")
        page.set_default_timeout(120000)
        errors = []
        page.on("pageerror", lambda error: errors.append(str(error)))
        page.goto(url + "?mock=settings&page=project")
        panel = page.locator(".project-scope")

        def button(name):
            return panel.get_by_role("button", name=name, exact=True)

        button("Выбрать проект").wait_for()
        page.evaluate(MOCK)
        button("Выбрать проект").click()
        button("Редактор").click()
        button("Получить код").click()
        button("Проверить допуск к отладке").wait_for(timeout=11000)
        assert not page.evaluate("debugOps.length")
        button("Проверить допуск к отладке").click()
        trace = panel.locator(".debug-trace")
        button("Запустить отладку копии").wait_for()
        assert page.evaluate("debugOps.length") == 1
        assert "v24.22.3" in trace.inner_text() and "inspector.mjs" in trace.inner_text()
        assert not trace.locator("script").count()
        assert not button("Шаг с обходом").count()
        button("Запустить отладку копии").click()
        button("Шаг с обходом").wait_for()
        assert "D65" in trace.inner_text() and "firstStop" in trace.inner_text()
        assert "456" in trace.inner_text() and "held" in trace.inner_text()
        assert not button("Сверить проверенную правку").is_enabled()
        assert page.evaluate("debugOps.length") == 2
        assert trace.evaluate("el => el.scrollWidth <= el.clientWidth + 1")
        assert 'gesture.mjs' in panel.inner_text()
        trace.evaluate("el => el.scrollIntoView({block:'start'})")
        panel.screenshot(path=OUTPUT / f"editor-trace-{width}.png")
        button("Шаг с обходом").click()
        trace.get_by_text("Временная точка снята", exact=False).wait_for()
        assert "ms = 65" in trace.inner_text()
        assert not button("Шаг с обходом").count()
        assert page.evaluate("debugOps[2]") == {"kind": "step_debug", "id": "ticket", "step": "over"}
        button("Проверить допуск к отладке").click()
        button("Остановить отладку").click()
        assert page.evaluate("debugOps.map(o=>o.kind)") == [
            "prepare_debug", "start_debug", "step_debug", "prepare_debug", "stop_debug"
        ]
        assert not errors, errors
        page.close()
    print("Two-step debugger approval, stack, values, one step and explicit stop passed at two widths")


if __name__ == "__main__":
    main(exercise)
