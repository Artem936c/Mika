"""Local-day views. A simulated IPC boundary; all planner logic has separate SQLite tests."""
from figure_check import main, OUTPUT


def check(browser,url):
    for language,w,h in [('ru',1410,900),('en',1040,730),('ru',760,620),('en',600,480)]:
        page=browser.new_page(viewport={'width':w,'height':h},reduced_motion='reduce')
        errors=[]
        page.on('pageerror',lambda e:errors.append(str(e)))
        page.set_default_timeout(9000)
        page.goto(f"{url}?mock=home&window&lang={language}&day",timeout=50000)
        page.locator('[data-home] canvas[data-ready=yes]').first.wait_for(timeout=50000)
        page.locator('[data-day-open=todos]').click()
        page.locator('[data-day=todos]').wait_for()
        report=page.locator('[data-todo="2"] [data-check]')
        assert report.is_disabled()
        page.locator('[data-task-text]').fill('Проверить код C++')
        page.locator('[data-minutes]').fill('7')
        page.locator('[data-save-task]').click()
        page.get_by_text('Проверить код C++',exact=True).first.wait_for()
        page.locator('[data-todo="1"] [data-check]').click()
        page.wait_for_function("()=>!document.querySelector('[data-todo=\"2\"] [data-check]')?.disabled")
        assert report.get_attribute('aria-pressed')=='false'
        page.screenshot(path=OUTPUT/f'day-todos-{w}.png',animations='disabled')
        page.locator('[data-section=today]').click()
        page.locator('[data-day=today] [data-gap]').first.wait_for()
        assert page.locator('[data-fit="2"]').count()==1
        page.locator('[data-reserve]').fill('18')
        page.locator('[data-reserve]').press('Tab')
        page.locator('[data-fit="2"]').wait_for(state='hidden')
        page.screenshot(path=OUTPUT/f'day-today-{w}.png',animations='disabled')
        page.locator('[data-arm]').first.click()
        page.locator('[data-before]').wait_for()
        page.locator('[data-section=time]').click()
        page.locator('[data-signal-name]').fill('Вода')
        page.locator('[data-duration]').fill('11')
        page.locator('[data-save-signal]').click()
        item=page.locator('[data-signal=timer]').filter(has_text='Вода')
        item.locator('[data-pause]').click()
        item.locator('[data-resume]').wait_for()
        left=item.locator('time').inner_text()
        item.locator('[data-extend]').click()
        mm,ss=left.split(':')
        item.locator('time').filter(has_text=f"{int(mm)+5:02d}:{ss}").wait_for()
        item.locator('[data-resume]').click()
        item.locator('[data-pause]').wait_for()
        page.screenshot(path=OUTPUT/f'day-time-{w}.png',animations='disabled')
        page.locator('[data-section=notes]').click()
        page.locator('[data-note="1"]').click()
        page.locator('blockquote').filter(has_text='23 500 ₽').wait_for()
        assert '23 700 ₽' in page.locator('[data-latest]').inner_text()
        page.locator('[data-body]').fill('Уточнить у автора')
        page.locator('[data-save-note]').click()
        page.locator('[data-note="1"]').click()
        assert page.locator('[data-body]').input_value()=='Уточнить у автора'
        assert '23 500 ₽' in page.locator('blockquote').first.inner_text()
        page.screenshot(path=OUTPUT/f'day-notes-{w}.png',animations='disabled')
        assert page.locator('[data-scroll]').evaluate("e=>e.scrollWidth<=e.clientWidth+2")
        assert not errors, errors
        page.locator('[data-nav=home]').click()
        page.locator('[data-profile]').select_option('call')
        page.locator('[data-home][data-profile-id=call]').wait_for()
        page.locator('[data-nav=notes]').click()
        page.locator('[data-day-locked]').wait_for()
        assert 'Уточнить у автора' not in page.content()
        assert '23 500 ₽' not in page.content()
        assert 'Проверить код C++' not in page.content()
        assert page.evaluate("()=>Object.keys(localStorage).every(k=>!localStorage[k].includes('Уточнить у автора'))")
        print("ok",language,w,h)
        page.close()


if __name__=="__main__":
    main(check)
