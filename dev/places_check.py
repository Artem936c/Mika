"""The workspace preview against local development data. No OS or mixer access."""
from figure_check import main, OUTPUT


def check(browser,url):
    for lang,w,h in [('ru',1410,900),('en',1040,730),('ru',760,620),('en',600,480)]:
        page=browser.new_page(viewport={'width':w,'height':h},reduced_motion='reduce')
        errors=[]
        page.on('pageerror',lambda e:errors.append(str(e)))
        page.set_default_timeout(9000)
        page.goto(f"{url}?mock=home&window&lang={lang}&places",timeout=50000)
        page.locator('[data-home] canvas[data-ready=yes]').first.wait_for(timeout=50000)
        page.locator('[data-nav=places]').click()
        page.locator('[data-review="0"]').click()
        page.locator('[data-fallback]').first.wait_for()
        assert page.locator('[data-map-window]').count()==2
        assert page.locator('[data-pick="2"]').input_value()==''
        page.locator('[data-pick="2"]').select_option('2')
        assert page.locator('[data-map-window]').count()==3
        page.screenshot(path=OUTPUT/f'places-review-{w}.png',animations='disabled')
        page.locator('[data-move]').click()
        page.locator('[data-previous]').click()
        page.locator('[data-move]').click()
        page.locator('[data-new-layout]').click()
        page.locator('[data-layout-name]').fill('Диаграммы')
        for idx in [0,1]:
            page.locator(f'[data-window="{idx}"]').check()
        page.screenshot(path=OUTPUT/f'places-capture-{w}.png',animations='disabled')
        page.locator('[data-save-layout]').click()
        page.get_by_text('Диаграммы',exact=True).first.wait_for()
        page.locator('[data-mode=play]').click()
        page.locator('[data-mode=play][aria-pressed=true]').wait_for()
        page.locator('[data-level]').fill('35')
        page.locator('[data-save-profile]').click()
        page.locator('[data-mode=call]').click()
        page.locator('[data-call]').wait_for()
        assert 'Диаграммы' not in page.locator('.workspace').inner_text()
        page.locator('[data-end-call]').click()
        page.locator('[data-mode=play][aria-pressed=true]').wait_for()
        assert page.locator('[data-level]').input_value()=='35'
        assert page.evaluate("()=>Object.keys(localStorage).every(k=>!localStorage[k].includes('Диаграммы'))")
        assert page.evaluate("()=>document.documentElement.scrollWidth<=innerWidth && ![...document.querySelectorAll('[data-places]')].some(e=>e.scrollWidth>e.clientWidth+2)")
        assert not errors, errors
        print('Layout, restore, custom capture and call OK',lang,w,h)
        page.close()


if __name__=='__main__':
    main(check)
