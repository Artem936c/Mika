"""Exercise the editor UI with a local, synthetic Tauri transport."""
from figure_check import OUTPUT, main

FIXTURE = """
() => {
  const api = window.__TAURI_INTERNALS__;
  const invoke = api.invoke.bind(api);
  const live = {
    identity: { product: 'vscode', window: 'b4a880dd', pid: 215, path: 'src/main.rs' },
    version: 17, dirty: true, selection: [0, 4],
    features: { reveal: true, edit: true, diagnostics: true, tests: false, debug: false },
  };
  const view = {
    document: live, selected: 'held', truncated: false, line: 2, line_count: 57,
    diagnostics: [{line: 21, error: true, message: 'Expected boolean <script>throw 1</script>'}],
    tests: [{line: 44, name: 'hold_is_not_double'}],
    proposal: null
  };
  const status = () => structuredClone({phase: 'active', view, reason: null});
  let pending = false;
  let report;
  window.ideAttempts = 0;
  window.editorResult = () => {
    live.dirty = false;
    live.version++;
    live.identity.product = 'visual_studio';
    live.identity.solution = {
      solution: 'Demo.sln', project: 'Smoke.vcxproj', configuration: 'Debug', platform: 'Any CPU',
      project_configuration: 'Debug', project_platform: 'x64', process: 313
    };
    view.stack = {pid: 313, frames: [{name: 'onHold', line: 24}]};
  };
  window.vscodePaused = () => {
    live.dirty = false;
    live.version++;
    delete live.identity.solution;
    live.identity.product = 'vscode';
    live.features.edit = false;
    view.paused_line = 36;
  };
  window.jetbrainsResult = mode => {
    live.dirty = false;
    live.version++;
    delete live.identity.solution;
    live.identity.product = 'jetbrains';
    live.features.edit = true;
    const sql = mode === 'sql';
    const language = sql ? 'database' : 'rust';
    live.identity.jetbrains = {
      product: sql ? 'datagrip' : 'rustrover', build: '243.28141.41', module: 'sample',
      language, configuration: sql ? null : {name: 'hold-test', kind: 'Cargo'}
    };
    const ready = mode === 'ready' || sql;
    live.environment = {
      indexing: mode === 'indexing', symbols: ready,
      modules: mode === 'missing' ? [] : [language, 'debugger']
    };
    view.symbols = ready ? [{line: 16, name: 'handle_hold'}] : [];
    view.tests = [];
    view.configurations = ready && !sql ? [{kind: 'Cargo', name: 'repeat-hold'}] : [];
    view.dialect = sql ? 'PostgreSQL' : null;
    view.paused_line = mode === 'ready' ? 17 : null;
  };
  api.invoke = async (name, args) => {
    if (name === 'review_project') { report = await invoke(name, args); return structuredClone(report); }
    if (!name.startsWith('ide_')) return invoke(name, args);
    if (name === 'ide_connect') {
      pending = true;
      return {id: 'test', code: '12345-00000000000000000000000000000000'};
    }
    if (name === 'ide_status') {
      if (pending) { pending = false; return {phase: 'pairing', view: null}; }
      return status();
    }
    if (name === 'ide_disconnect') return true;
    if (name !== 'ide_action' || !args.action) throw Error('Unexpected command');
    switch (args.action.kind) {
      case 'reveal': window.revealed = args.action.line; break;
      case 'import': report.files[0].editor = live.version; return {status: status(), report: structuredClone(report)};
      case 'offer':
        view.proposal = {id:'change-1',before:'held',after:'seen',old_hash:'aaa12345',new_hash:'bbb12345'};
        break;
      case 'apply':
        if (args.action.proposal !== 'change-1') throw Error('Incorrect action');
        window.ideAttempts++; view.stack = null; live.dirty = true; live.version++; view.selected = 'seen'; view.proposal = null;
        break;
      case 'read': break;
      default: throw Error('Unexpected operation');
    }
    return {status: status(), report: null};
  };
}
"""


def exercise(browser, url):
    for width in (1060, 760):
        page = browser.new_page(viewport={"width": width, "height": 740}, reduced_motion="reduce")
        page.set_default_timeout(45000)
        errors = []
        page.on("pageerror", lambda error: errors.append(str(error)))
        page.goto(url + "?mock=settings&page=project")
        panel = page.locator(".project-scope")

        def button(name):
            return panel.get_by_role("button", name=name, exact=True)

        button("Выбрать проект").wait_for()
        page.evaluate(FIXTURE)
        button("Выбрать проект").click()
        button("Редактор").click()
        button("Получить код").click()
        panel.get_by_text("Жду подключения").wait_for()
        panel.locator(".credential").wait_for()
        panel.get_by_text("Версия 17").wait_for()
        assert not panel.locator(".credential").count()
        assert not panel.get_by_text("Сверить проверенную правку").count()
        assert panel.get_by_text("hold_is_not_double").count() == 1
        assert panel.locator(".reference script").count() == 0
        panel.locator(".reference").first.click()
        page.wait_for_function("window.revealed === 21")
        button("Взять текст в копию").click()
        panel.get_by_text("Копия обновлена.", exact=False).wait_for()
        assert panel.evaluate("""el => {
            const box = el.getBoundingClientRect();
            return el.scrollWidth <= el.clientWidth + 1 && box.top >= 0 && box.bottom <= innerHeight;
        }""")
        panel.screenshot(path=OUTPUT / f"editor-live-{width}.png")
        button("К файлам").click()
        panel.get_by_text("Буфер 17", exact=True).wait_for()
        page.evaluate("editorResult()")
        button("Редактор").click()
        button("Получить код").click()
        panel.locator(".editor-panel h4").filter(has_text="Visual Studio").wait_for()
        assert "Smoke.vcxproj" in panel.inner_text()
        assert "Any CPU" in panel.inner_text() and "x64" in panel.inner_text()
        panel.get_by_text("onHold").click()
        page.wait_for_function("window.revealed === 24")
        button("Сверить проверенную правку").click()
        panel.locator(".compare").get_by_text("seen").wait_for()
        assert page.evaluate("window.ideAttempts") == 0
        assert panel.evaluate("""el => {
            const box = el.getBoundingClientRect();
            return el.scrollWidth <= el.clientWidth + 1 && box.top >= 0 && box.bottom <= innerHeight;
        }""")
        panel.screenshot(path=OUTPUT / f"editor-proposal-{width}.png")
        button("Заменить выделение в редакторе").click()
        panel.get_by_text("Замена подтверждена", exact=False).wait_for()
        assert page.evaluate("window.ideAttempts") == 1
        button("Отключить").click()
        assert "seen" not in panel.inner_text()
        page.evaluate("vscodePaused()")
        button("Получить код").click()
        panel.get_by_text("Позиция отладчика", exact=False).click()
        page.wait_for_function("window.revealed === 36")
        assert not panel.get_by_text("Сверить проверенную правку").count()
        button("Отключить").click()
        for mode in ("indexing", "missing", "ready", "sql"):
            page.evaluate("mode => jetbrainsResult(mode)", mode)
            button("Получить код").click()
            host = "DataGrip" if mode == "sql" else "RustRover"
            panel.locator(".editor-panel h4").filter(has_text=host).wait_for(timeout=12000)
            if mode == "indexing":
                assert "Идёт индексация" in panel.inner_text()
            if mode == "missing":
                assert "Модуль языка недоступен" in panel.inner_text()
            if mode in ("indexing", "missing"):
                assert "handle_hold" not in panel.inner_text()
            if mode == "ready":
                assert "hold-test" in panel.inner_text() and "repeat-hold" in panel.inner_text()
                panel.get_by_text("handle_hold").click()
                page.wait_for_function("window.revealed === 16")
                panel.get_by_text("Позиция отладчика", exact=False).click()
                page.wait_for_function("window.revealed === 17")
            if mode == "sql":
                assert "PostgreSQL" in panel.inner_text() and "Запросы не выполняются" in panel.inner_text()
            button("Отключить").click()
        button("Закрыть копию").click()
        button("Выбрать проект").wait_for()
        assert not errors, errors
        page.close()
    print("Editor pairing, import, edit, paused frame, VS solution, JetBrains modules and disconnect passed at two widths")


if __name__ == "__main__":
    main(exercise)
