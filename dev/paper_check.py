"""UI uses generated fixtures. Native input identities and writes are tested in Rust."""
from figure_check import OUTPUT, main

def check(browser,url):
    for lang,w,h in [('ru',1410,900),('en',1040,730),('ru',760,620),('en',600,480)]:
        p=browser.new_page(viewport={'width':w,'height':h},reduced_motion='reduce')
        errors=[]
        p.on('pageerror',lambda e:errors.append(str(e)))
        p.set_default_timeout(7000)
        p.goto(f'{url}?mock=home&window&lang={lang}',timeout=55000)
        p.locator('[data-home] canvas[data-ready=yes]').first.wait_for(timeout=50000)
        def el(s): return p.locator('[data-'+s+']').first
        def click(s): el(s).click()
        def shot(s):
            p.wait_for_timeout(100)
            assert el('scroll').evaluate('s=>s.scrollWidth<=s.clientWidth+1'), (lang,w,s)
            p.screenshot(path=OUTPUT/f'paper-{s}-{w}.png',animations='disabled')
        click('nav=docs')
        el('paper-begin').wait_for()
        shot('start')
        click('paper-begin')
        el('paper-file="3"').wait_for()
        assert '84900' not in el('papers').inner_text()
        el('paper-query').fill('84900')
        el('paper-query').press('Enter')
        el('paper-hit').wait_for()
        assert not p.locator('[data-paper-quote]').count()
        click('paper-hit')
        el('paper-quote').wait_for()
        assert '84900' in el('paper-quote').inner_text()
        shot('search')
        click('paper-sheet')
        assert not p.locator('[data-paper-quote]').count()
        el('paper-template').select_option('0')
        el('paper-year').fill('2026')
        el('paper-month').select_option('03')
        click('paper-check')
        el('paper-issue=period').wait_for()
        assert not p.locator('[data-paper-save]').count()
        el('paper-issue=period').scroll_into_view_if_needed()
        shot('date')
        click('paper-date="2"')
        el('paper-quote').wait_for()
        assert '21.02.2026' in el('paper-quote').inner_text()
        click('paper-replace="2"')
        el('paper-total').wait_for()
        assert not p.locator('[data-paper-quote]').count()
        def number(s):
            return ''.join(c for c in el(s).inner_text() if c.isdigit())
        assert number('paper-total')=='297400'
        assert number('paper-delta')=='32200'
        click('paper-price="2"')
        el('paper-quote').wait_for()
        assert '96200' in el('paper-quote').inner_text()
        shot('price')
        click('paper-hide')
        click('paper-save')
        el('paper-saved').wait_for()
        assert not p.locator('[data-paper-save]').count()
        shot('saved')
        click('paper-end')
        el('paper-begin').wait_for()
        assert 'Центр' not in el('papers').inner_text()
        assert not errors, errors
        print('Sources, quote, period, single replacement, verified copy, close OK',lang,w)
        p.close()

if __name__=='__main__':
    main(check)
