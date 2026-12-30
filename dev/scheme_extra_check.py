"""Check the remaining entry paths and call-time boundaries."""
from figure_check import main,OUTPUT

def check(browser,url):
    for lang,w,h in [('ru',1360,860),('en',760,620)]:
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
        click('nav=commands')
        click('scheme-mic')
        assert el('scheme-phrase').input_value()=='Собери отчёт за март'
        assert not p.locator('[data-scheme-editor]').count()
        click('scheme-new')
        el('scheme-name').fill('Тест' if lang=='ru' else 'Test')
        el('scheme-name').press('Tab')
        click('scheme-add')
        click('scheme-params')
        click('scheme-param-new')
        click('scheme-node="s1"')
        el('scheme-job').select_option('show')
        click('scheme-save')
        el('scheme-version="1"').wait_for()
        click('scheme-back')
        click('scheme-template="sum"')
        click('scheme-show')
        click('demo-pick')
        click('demo-choice="31"')
        click('demo-choice="32"')
        click('demo-begin')
        el('demonstration=outside').wait_for()
        click('demo-end')
        el('demonstration=stopped').wait_for()
        click('demo-exclude="1"')
        click('scheme-demo')
        assert p.locator('[data-scheme-node]').count()==5
        click('scheme-undo')
        assert p.locator('[data-scheme-node]').count()==2
        click('scheme-redo')
        assert p.locator('[data-scheme-node]').count()==5
        click('scheme-save')
        el('scheme-version="1"').wait_for()
        assert not errors,errors
        print('Local phrase, keyboard, manual, example, inserted demo and undo OK',lang,w)
        p.close()

if __name__=='__main__':
    main(check)
