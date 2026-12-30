"""Exercise reviewed minutes and position-specific Word edits with isolated UI samples."""
from figure_check import OUTPUT,main

def check(browser,url):
    for lang,w,h in [('ru',1410,900),('en',1080,740),('ru',760,620),('en',600,480)]:
        p=browser.new_page(viewport={'width':w,'height':h},reduced_motion='reduce')
        errors=[]
        p.on('pageerror',lambda e:errors.append(str(e)))
        p.set_default_timeout(7100)
        p.goto(f'{url}?mock=home&window&lang={lang}&paper-word',timeout=55000)
        p.locator('[data-home] canvas[data-ready=yes]').first.wait_for(timeout=50000)
        def el(s):return p.locator('[data-'+s+']').first
        def click(s):el(s).click()
        def missing(s):assert not p.locator('[data-'+s+']').count(),s
        def shot(s):
            p.wait_for_timeout(90)
            assert el('scroll').evaluate('s=>s.scrollWidth<=s.clientWidth+1'), (lang,w,s)
            p.screenshot(path=OUTPUT/f'word-{s}-{w}.png',animations='disabled')
        click('nav=docs')
        click('paper-begin')
        click('paper-word')
        missing('minutes-title')
        click('word-read')
        el('minutes-title').fill('Подготовка к выпуску')
        assert el('minutes-preview').is_disabled()
        el('minutes-line="3"').select_option('decision')
        el('minutes-line="5"').select_option('proposal')
        shot('selection')
        click('minutes-preview')
        el('word-page').wait_for()
        result=el('word-page').inner_text()
        for text in ['Подготовка к выпуску','21.03.2026','Предложение','Не указан']:
            assert text in result,text
        assert 'Личное' not in result
        click('word-back')
        missing('copy-save')
        assert el('minutes-line="5"').input_value()=='proposal'
        click('minutes-preview')
        el('copy-save').wait_for()
        shot('report')
        click('copy-save')
        el('copy-saved').wait_for()
        click('word-back')
        el('word-file').select_option('1')
        missing('copy-save')
        missing('minutes-preview')
        click('word-read')
        el('word-target').select_option('5')
        el('word-edit').fill('Новая версия для второй главы.')
        click('word-compare')
        el('copy-save').wait_for()
        assert 'Новая версия для второй главы.' in el('word-after').inner_text()
        shot('change')
        click('copy-save')
        el('copy-saved').wait_for()
        missing('copy-save')
        click('paper-end')
        el('paper-begin').wait_for()
        assert not errors,errors
        print('Decisions, proposal, missing due date, excluded notes, positional DOCX, copy OK',lang,w)
        p.close()

if __name__=='__main__':
    main(check)
