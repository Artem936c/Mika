"""Recorded semantic controls in a local fixture. No real control or replay."""
from figure_check import main, OUTPUT


def check(browser,url):
    for lang,w,h in [('ru',1410,900),('en',1040,730),('ru',760,620),('en',600,480)]:
        p=browser.new_page(viewport={'width':w,'height':h},reduced_motion='reduce')
        errors=[]
        p.on('pageerror',lambda e:errors.append(str(e)))
        p.set_default_timeout(10000)
        p.goto(f'{url}?mock=home&window&lang={lang}',timeout=55000)
        p.locator('[data-home] canvas[data-ready=yes]').first.wait_for(timeout=50000)
        def click(name):
            p.locator('[data-'+name+']').first.click()
        click('nav=commands')
        click('demo-pick')
        assert p.locator('[data-demo-begin]').is_disabled()
        click('demo-choice="31"')
        click('demo-choice="32"')
        click('demo-begin')
        p.locator('[data-demonstration=outside]').wait_for()
        rows=p.locator('[data-demo-step]')
        assert rows.count()==4
        original=rows.all_inner_texts()
        assert 'studio.exe' not in p.locator('[data-demonstration]').inner_text()
        p.screenshot(path=OUTPUT/f'demo-{w}.png',animations='disabled')
        click('demo-pause')
        p.locator('[data-demonstration=watching]').wait_for()
        click('demo-repeat="1"')
        p.locator('[data-demonstration=paused]').wait_for()
        new=rows.all_inner_texts()
        assert new[1]!=original[1]
        for i in [0,2,3]:
            assert new[i]==original[i]
        click('demo-end')
        p.locator('[data-demonstration=stopped]').wait_for()
        assert not p.locator('[data-demo-repeat]').count()
        click('demo-exclude="2"')
        assert p.locator('[data-demo-exclude="2"]').get_attribute('aria-pressed')=='true'
        assert p.locator('[data-scroll]').evaluate('s=>s.scrollWidth<=s.clientWidth+2')
        click('demo-discard')
        click('demo-discard')
        p.locator('[data-demonstration=new]').wait_for()
        assert not errors,errors
        print('Pick, outside, resume, isolated repair, finish and exclude OK',lang,w,h)
        p.close()


if __name__=='__main__':
    main(check)
