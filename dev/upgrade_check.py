"""Exercise onboarding, cross-version import and explicit same-version choices."""
from figure_check import APP_VERSION, OUTPUT, main

TRANSPORT = """
legacy => {
  const api = window.__TAURI_INTERNALS__;
  const invoke = api.invoke.bind(api);
  const blocked = ['rules_allow', 'tasks'];
  window.applied = [];
  window.localSetup = [];
  api.invoke = async (name, args) => {
    if (name === 'set_cloud_access') window.localSetup.push(args.ask);
    if (name === 'finish_onboarding') window.localSetup.push('done');
    if (name === 'backup_import_apply') window.applied.push(args.categories);
    const raw = await invoke(name, args);
    if (!name.startsWith('backup_import_') || !raw) return raw;
    const result = structuredClone(raw);
    const version = legacy ? '0.6.3' : '__CURRENT_VERSION__';
    if (name === 'backup_import_pick') result.app_version = version;
    if (name === 'backup_import_preview') {
      result.file.app_version = version;
      for (const row of result.categories) {
        if (legacy && blocked.includes(row.id)) row.available = row.selected = false;
      }
      if (legacy) result.switched_off.push({id:'automatic_listening'}, {id:'history_cleanup'});
    }
    result.version_change = legacy;
    return result;
  };
}
""".replace("__CURRENT_VERSION__", APP_VERSION)


def exercise(browser, url):
    for locale in ("ru", "en"):
        ru = locale == "ru"
        page = browser.new_page(viewport={"width": 820, "height": 760}, reduced_motion="reduce")
        page.set_default_timeout(120000)
        errors = []
        page.on("pageerror", lambda error: errors.append(str(error)))
        page.goto(url + "?mock=chat&welcome&lang=" + locale)
        start = page.get_by_role("button", name="Начать без ключа" if ru else "Start without a key")
        start.wait_for()
        assert ("сколько времени?" if ru else "what time is it?") in page.locator(".wel").inner_text()
        page.evaluate(TRANSPORT, True)
        start.click()
        page.wait_for_function("window.localSetup.includes('done')")
        assert page.evaluate("window.localSetup") == [False, "done"]
        for legacy in (True, False):
            page.goto(url + "?mock=settings&page=general&backup_plain&lang=" + locale)
            panel = page.locator(".bk")
            panel.wait_for()
            page.evaluate(TRANSPORT, legacy)
            panel.get_by_role("button", name="Восстановить из копии…" if ru else "Restore from a backup…").click()
            rows = panel.locator(".cat")
            rows.first.wait_for(timeout=18000)
            note = panel.locator(".version-note")
            assert bool(note.count()) == legacy
            if legacy:
                assert ("разрешения" if ru else "Always-allow") in note.inner_text()
                assert ("по расписанию" if ru else "scheduled tasks") in note.inner_text()
                assert ("старых диалогов" if ru else "old conversations") in panel.inner_text()
                assert ("прослушивание" if ru else "Automatic listening") in panel.inner_text()
            for label, count in [
                ("Задачи по расписанию" if ru else "Scheduled tasks", "2"),
                ("Разрешения «всегда»" if ru else "“Always” permissions", "4"),
            ]:
                row = rows.filter(has_text=label)
                box = row.get_by_role("checkbox")
                assert not box.is_checked() and box.is_disabled() == legacy
                assert count in row.locator(".ct").inner_text()
                if not legacy:
                    box.check()
            assert panel.evaluate("p => p.scrollWidth <= p.clientWidth + 1")
            if legacy:
                note.evaluate("p => p.scrollIntoView({block:'start'})")
                page.screenshot(path=OUTPUT / f"upgrade-{locale}.png")
            panel.get_by_role("button", name="Восстановить" if ru else "Restore", exact=True).click()
            assert not page.evaluate("window.applied.length")
            panel.get_by_role("button", name="Точно восстановить" if ru else "Really restore").click()
            panel.get_by_text("Восстановлено" if ru else "Restored", exact=True).wait_for(timeout=18000)
            applied = page.evaluate("window.applied")
            assert len(applied) == 1
            assert "commands" in applied[0] and "history" in applied[0]
            assert ("tasks" in applied[0]) != legacy
            assert ("rules_allow" in applied[0]) != legacy
            assert bool(note.count()) == legacy
        assert not errors, errors
        page.close()
    print("Local onboarding, both backup versions, disabled selections, counts and confirmations passed in RU and EN")


if __name__ == "__main__":
    main(exercise)
