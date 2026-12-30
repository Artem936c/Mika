"""Read-only visual commands and per-run inputs. The native engine is tested in Rust."""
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
        click('nav=commands')
        click('scheme-template="sum"')
        assert el('scheme-run').is_disabled()
        click('scheme-save')
        el('scheme-version="1"').wait_for()
        click('scheme-run')
        assert el('run-start').is_disabled()
        el('run-input="p1"').fill('128400; 96200; 72800')
        click('run-start')
        el('run-result=ok').wait_for()
        assert '297400' in el('run-value=sum').inner_text().replace(' ','').replace(',','').replace('\xa0','').replace('\u202f','')
        p.screenshot(path=OUTPUT/f'run-{w}.png',animations='disabled')
        click('run-close')
        click('scheme-run')
        assert el('run-input="p1"').input_value()==''
        click('run-close')
        click('scheme-back')
        click('scheme-template="report"')
        click('scheme-save')
        el('scheme-version="1"').wait_for()
        click('scheme-run')
        el('run-report-period').wait_for()
        el('run-report-year').fill('2026')
        assert el('run-report-period').input_value()=='3'
        click('run-report-start')
        el('paper-command').wait_for()
        assert el('paper-month').is_disabled()
        assert el('paper-month').input_value()=='03'
        assert el('paper-year').input_value()=='2026'
        el('paper-template').select_option('0')
        click('paper-check')
        el('paper-issue=period').wait_for()
        assert not el('bundle-build').count()
        click('paper-replace="2"')
        el('bundle-ready').wait_for()
        assert not el('paper-save').count()
        assert el('paper-stage=save').count()
        p.screenshot(path=OUTPUT/f'run-month-{w}.png',animations='disabled')
        click('bundle-save')
        click('bundle-another')
        el('paper-stage=present').wait_for()
        assert '(2)' in el('bundle-done').inner_text()
        click('paper-end')
        click('nav=commands')
        if el('run-close').count():
            click('run-close')
        if el('scheme-back').count():
            click('scheme-back')
        click('scheme-template="contact"')
        click('scheme-save')
        el('scheme-version="1"').wait_for()
        click('scheme-run')
        el('telegram-contact').wait_for()
        assert el('telegram-contact').input_value() == ''
        assert el('telegram-run').is_disabled()
        assert not p.locator('[data-telegram-result]').count()
        assert not p.locator('[data-run-start]').count()
        click('run-close')
        assert el('scroll').evaluate('s=>s.scrollWidth<=s.clientWidth+2')
        assert not errors,errors
        print('Local inputs, explicit start, values do not carry, monthly command and empty contact gated',lang,w)
        p.close()

if __name__=='__main__':
    main(check)
