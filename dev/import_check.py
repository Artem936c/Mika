"""The WebView gets synthetic inputs. The native parsers and saves have Rust tests."""
from figure_check import OUTPUT, main

def check(browser,url):
    for lang,w,h in [('ru',1410,900),('en',1040,730),('ru',760,620),('en',600,480)]:
        p=browser.new_page(viewport={'width':w,'height':h},reduced_motion='reduce')
        errors=[]
        p.on('pageerror',lambda e:errors.append(str(e)))
        p.set_default_timeout(7000)
        p.goto(f'{url}?mock=home&window&lang={lang}&paper-import',timeout=55000)
        p.locator('[data-home] canvas[data-ready=yes]').first.wait_for(timeout=50000)
        def el(s): return p.locator('[data-'+s+']').first
        def click(s): el(s).click()
        def missing(s): assert not p.locator('[data-'+s+']').count(),s
        def shot(s):
            p.wait_for_timeout(140)
            assert el('scroll').evaluate('s=>s.scrollWidth<=s.clientWidth+1'), (lang,w,s)
            p.screenshot(path=OUTPUT/f'import-{s}-{w}.png',animations='disabled')
        click('nav=docs')
        click('paper-begin')
        click('paper-csv')
        missing('csv-table')
        click('csv-read')
        el('csv-id').select_option('0')
        el('csv-date').select_option('1')
        el('csv-amount').select_option('2')
        click('csv-check')
        el('csv-issue=repeated').wait_for()
        missing('copy-save')
        missing('csv-total')
        shot('review')
        click('csv-again')
        el('csv-duplicates').select_option('drop_identical')
        click('csv-check')
        el('csv-total').wait_for()
        assert ''.join(c for c in el('csv-total').inner_text() if c.isdigit())=='123480'
        for x in ['017','2–3','=cmd','2026-03-12']:
            assert x in el('csv-table').inner_text(),x
        shot('export')
        click('copy-save')
        el('copy-saved').wait_for()
        missing('copy-save')
        click('paper-text')
        missing('copy-saved')
        click('text-read')
        el('text-section').select_option('13')
        el('text-change').wait_for()
        assert el('text-change').input_value()=='Второй абзац.\nПодробности.'
        missing('copy-save')
        el('text-change').fill('Готово к проверке.')
        click('text-diff')
        el('copy-save').wait_for()
        assert 'Готово к проверке.' in el('text-after').inner_text()
        assert 'Подробности.' in el('text-before').inner_text()
        shot('compare')
        click('text-again')
        missing('copy-save')
        assert el('text-change').input_value()=='Готово к проверке.'
        click('text-diff')
        click('copy-save')
        el('copy-saved').wait_for()
        missing('copy-save')
        click('paper-end')
        el('paper-begin').wait_for()
        assert 'Готово к проверке.' not in el('papers').inner_text()
        assert not errors,errors
        print('CSV lossless, duplicates, typed preview, MD diff/revise, save, close OK',lang,w)
        p.close()

if __name__=='__main__':
    main(check)
