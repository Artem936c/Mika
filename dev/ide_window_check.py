"""Verify the read-only window path with a synthetic local selection."""
from figure_check import main

MOCK = """
() => {
  const api = window.__TAURI_INTERNALS__;
  const invoke = api.invoke.bind(api);
  window.ideList = [];
  api.invoke = async (name, args) => {
    if (!name.startsWith('ide_')) return invoke(name, args);
    window.ideList.push([name, args]);
    if (name === 'ide_window_choices') return [
      {token:'first', title:'main.rs • A', process:'editor', pid:123, display:[0,0,800,700]},
      {token:'other', title:'main.rs • B', process:'editor', pid:234, display:[-800,0,800,700]},
    ];
    if (name === 'ide_window_read' && args.token === 'other') return {
      text:'held <script>throw false</script>', lines:[9,19], limited:false, disk:true
    };
    if (name === 'ide_window_cancel') return true;
    throw new Error('Unexpected command ' + name);
  };
}
"""


def exercise(browser, url):
    page = browser.new_page(viewport={"width": 760, "height": 740}, reduced_motion="reduce")
    page.set_default_timeout(60000)
    page.goto(url + "?mock=settings&page=project")
    panel = page.locator(".project-scope")

    def button(name):
        return panel.get_by_role("button", name=name, exact=True)

    button("Выбрать проект").wait_for()
    page.evaluate(MOCK)
    button("Выбрать проект").click()
    button("Редактор").click()
    button("Выбрать окно без расширения").wait_for(timeout=8000)
    button("Выбрать окно без расширения").click()
    panel.get_by_text("main.rs • A").click()
    button("Отменить чтение").click()
    assert page.evaluate("ideList.every(([op]) => op !== 'ide_window_read')")
    button("Выбрать окно без расширения").click()
    panel.get_by_text("main.rs • B").click()
    panel.get_by_text("held <script>throw false</script>").wait_for(timeout=13500)
    assert "9, 19" in panel.inner_text()
    assert panel.locator(".window-choice script").count() == 0
    assert "скрытый текст" in panel.inner_text().lower()
    assert page.evaluate("""() => {
        const read = ideList.filter(([action]) => action === 'ide_window_read');
        return read.length === 1 && read[0][1].token === 'other' &&
          !ideList.some(([action]) => action === 'ide_action');
    }""")
    button("К файлам").click()
    assert "held <script>" not in panel.inner_text()
    button("Закрыть копию").click()
    page.close()
    print("Read-only editor fallback passed with two monitors, cancellation, escaped text and no edit actions")


if __name__ == "__main__":
    main(exercise)
