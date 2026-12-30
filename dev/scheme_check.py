"""Visual command editor in a Tauri fixture. No I/O or access to real windows."""
from figure_check import main,OUTPUT

def check(browser,url):
    for lang,w,h in [('ru',1410,900),('en',1040,730),('ru',760,620),('en',600,480)]:
        p=browser.new_page(viewport={'width':w,'height':h},reduced_motion='reduce')
        errors=[]
        p.on('pageerror',lambda e:errors.append(str(e)))
        p.set_default_timeout(10000)
        p.goto(f'{url}?mock=home&window&lang={lang}',timeout=55000)
        p.locator('[data-home] canvas[data-ready=yes]').first.wait_for(timeout=50000)
        def el(s):
            return p.locator('[data-'+s+']').first
        def click(s):
            el(s).click()
        def no_clip():
            assert el('scroll').evaluate('s=>s.scrollWidth<=s.clientWidth+2')
        click('nav=commands')
        el('scheme-new').wait_for()
        no_clip()
        p.screenshot(path=OUTPUT/f'schemes-{w}.png',animations='disabled')
        el('scheme-phrase').fill('Собери отчёт за март без поиска' if lang=='ru' else 'Prepare a report for March without search')
        click('scheme-from-text')
        el('scheme-editor').wait_for()
        assert p.locator('[data-scheme-node]').count()==5
        click('scheme-node="s1"')
        click('scheme-graph')
        no_clip()
        assert p.locator('[data-scheme-drawing] button.port').evaluate_all('items=>items.length===10 && items.every(b=>b.scrollHeight<=b.clientHeight+2)')
        assert el('scheme-graph').evaluate('b=>b.clientHeight<42')
        p.screenshot(path=OUTPUT/f'graph-{w}.png',animations='disabled')
        click('scheme-list')
        el('scheme-fallback').select_option('s1')
        el('scheme-issue=cycle').wait_for()
        assert el('scheme-save').is_disabled()
        click('scheme-undo')
        click('scheme-save')
        el('scheme-version="1"').wait_for()
        el('scheme-correction').fill('В этот раз апрель')
        click('scheme-adjust')
        el('scheme-once="p1"').wait_for()
        el('scheme-correction').fill('Впредь апрель')
        click('scheme-adjust')
        assert not p.locator('[data-scheme-once="p1"]').count()
        click('scheme-save')
        el('scheme-version="2"').wait_for()
        click('scheme-versions')
        click('scheme-compare="1"')
        el('scheme-diff="p1"').wait_for()
        click('scheme-restore')
        el('scheme-version="3"').wait_for()
        click('scheme-trial')
        el('scheme-preview').wait_for()
        click('scheme-preview-next')
        no_clip()
        p.screenshot(path=OUTPUT/f'scheme-trial-{w}.png',animations='disabled')
        click('scheme-close-trial')
        click('scheme-back')
        click('scheme-copy')
        click('scheme-save')
        el('scheme-version="1"').wait_for()
        click('scheme-back')
        assert p.locator('[data-scheme-open]').count()==2
        click('scheme-delete')
        click('scheme-confirm')
        p.locator('[data-scheme-open]').nth(1).wait_for(state='detached')
        assert p.locator('[data-scheme-open]').count()==1
        click('scheme-sources')
        click('scheme-source="source5"')
        assert p.locator('[data-scheme-node]').count()==2
        no_clip()
        assert not errors,errors
        print('Graph, list, validation, revisions, overrides, trial, copy, source OK',lang,w,h)
        p.close()

if __name__=='__main__':
    main(check)
