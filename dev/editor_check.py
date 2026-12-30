"""Personal widget flow through Svelte and the development bridge only."""
from figure_check import main, OUTPUT


def check(browser, url):
    for lang,w,h in [('ru',1410,900),('en',1040,730),('ru',760,620),('en',600,480)]:
        p=browser.new_page(viewport={'width':w,'height':h},reduced_motion='reduce')
        errors=[]
        p.on('pageerror',lambda err:errors.append(str(err)))
        p.set_default_timeout(9000)
        p.goto(f'{url}?mock=home&window&lang={lang}',timeout=55000)
        p.locator('[data-home] canvas[data-ready=yes]').first.wait_for(timeout=50000)
        def click(attr):
            p.locator(f'[data-{attr}]').first.click()
        def select(attr,value):
            p.locator(f'[data-{attr}]').select_option(value)
        def fits():
            assert p.locator('dialog .inner').evaluate('s=>s.scrollWidth<=s.clientWidth+1')
        click('add-widget')
        click('add-key=region')
        tile=p.locator('[data-tile=region]').first
        tile.locator('button.primary').click()
        tile.locator('button.source').click()
        click('field="1"')
        click('field-add')
        click('field="3"')
        assert tile.locator('[data-widget-field=combined]').is_visible()
        click('field-design')
        p.locator('[data-name]').wait_for()
        assert p.locator('[data-variant]').input_value()=='0'
        assert p.locator('[data-check-field=time]').get_attribute('aria-pressed')=='false'
        p.locator('[data-phrase]').fill('Оставь процент и этап на втором мониторе' if lang=='ru' else 'Keep percent and stage on display two')
        click('apply')
        assert p.locator('[data-display]').input_value()=='2'
        click('rule')
        select('reaction','speak')
        select('format','gauge')
        click('collapse')
        click('dictate')
        assert p.locator('[data-button]').input_value()=='journal'
        click('trial')
        p.locator('[data-result]').wait_for()
        assert p.locator('[data-result] b').all_text_contents()==['0','0','1']
        fits()
        p.screenshot(path=OUTPUT/f'editor-{w}.png',animations='disabled')
        click('save')
        p.locator('[data-editor]').wait_for(state='hidden')
        assert tile.get_attribute('data-pinned')=='true'
        assert tile.locator('[data-widget-field=combined]').is_visible()
        if w>=1000:
            click('nav=orders')
            p.wait_for_timeout(2500)
            click('nav=home')
            tile.locator('[data-widget-field=combined]').wait_for()
        click('personal')
        p.locator('[data-copy]').wait_for()
        click('copy')
        select('pw-profile','call')
        select('button','none')
        click('check-field=stage')
        click('undo')
        assert p.locator('[data-check-field=stage]').get_attribute('aria-pressed')=='true'
        click('save')
        click('personal')
        select('variant','2')
        assert p.locator('[data-pw-profile]').input_value()=='call'
        click('delete')
        click('delete')
        click('personal')
        p.locator('[data-copy]').wait_for()
        assert p.locator('[data-variant] option').count()==2
        assert p.locator('[data-button]').input_value()=='journal'
        click('copy')
        select('source','load')
        click('rule')
        click('trial')
        assert p.locator('[data-hold]').input_value()=='120'
        fits()
        assert not errors,errors
        print('Combined fields, edit, local preview, pin, copy, undo and delete OK',lang,w,h)
        p.close()


if __name__=='__main__':
    main(check)
