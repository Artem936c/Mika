"""Exercise the desktop widgets against the local mock bridge. No live windows."""
from figure_check import OUTPUT, main


def check(browser, url):
    for lang, width, height in [('ru',1410,900), ('en',1040,730), ('ru',760,620), ('en',600,480)]:
        p=browser.new_page(viewport={'width':width,'height':height},reduced_motion='reduce')
        errors=[]
        p.on('pageerror',lambda e: errors.append(str(e)))
        p.set_default_timeout(15000)

        def el(key):
            return p.locator('[data-'+key+']').first

        def click(key):
            el(key).click()

        def send(name):
            p.evaluate("name=>window.dispatchEvent(new CustomEvent('mika-job-test',{detail:name}))",name)

        def selected(ident, text):
            p.evaluate("""([id,text])=>window.__TAURI_INTERNALS__.invoke('plugin:event|emit',{
              event:'mika://ui',payload:{action:'selection',id,text,app:'Fixture'}
            })""",[ident,text])

        def shot(label):
            assert p.locator('main').first.evaluate('e=>e.scrollWidth<=e.clientWidth+2')
            assert el('scroll').evaluate('e=>e.scrollWidth<=e.clientWidth+2')
            p.screenshot(path=OUTPUT/f'results-{label}-{width}.png',animations='disabled')

        try:
            p.goto(f'{url}?mock=home&window&lang={lang}&runFixture=partial',timeout=90000)
            p.locator('[data-home] canvas[data-ready=yes]').first.wait_for(timeout=90000)
            for key in ['orders','quick','runs']:
                click('add-widget')
                click('add-key='+key)
            el('open-run="21"').wait_for()
            send('gap')
            el('job-widget=unknown').wait_for()
            assert not el('open-run').count()
            send('complete')
            if el('resync').count():
                click('resync')
            el('job-widget=partial').wait_for()
            send('late-error')
            click('open-failures="21"')
            journal=el('journal-id="21"')
            journal.locator('li[data-seq="4"]').wait_for()
            assert journal.locator('li').count()==1
            shot('error')
            click('nav=home')
            click('open-run="21"')
            journal.locator('li[data-seq="1"]').wait_for()
            assert journal.locator('li').count()==4
            click('nav=home')
            click('open-orders')
            el('assignment-board').wait_for()
            click('nav=home')
            click('quick-selection')
            el('tile=quick').get_by_role('status').wait_for()
            selected('81','Private note 81')
            p.locator('.sel').filter(has_text='Private note 81').wait_for()
            click('nav=home')
            click('quick-selection')
            p.locator('.sel').filter(has_text='Private note 81').wait_for()
            selected('82','Private note 82')
            p.locator('.sel').filter(has_text='Private note 82').wait_for()
            p.evaluate("""()=>window.__TAURI_INTERNALS__.invoke('plugin:event|emit',{
              event:'mika://ui',payload:{action:'selection_revoked',id:'81'}
            })""")
            assert 'Private note 82' in p.locator('.sel').inner_text()
            click('nav=home')
            assert 'Private note' not in el('tile=quick').inner_text()
            click('quick-selection')
            assert 'Private note 81' not in p.locator('main').first.inner_text()
            assert 'Private note 82' in p.locator('.sel').inner_text()
            click('nav=commands')
            click('scheme-template="sum"')
            click('scheme-params')
            el('scheme-input="p1"').fill('128400; 96200; 72800')
            el('scheme-input="p1"').blur()
            click('scheme-settings')
            el('scheme-activation').fill('сверить сумму' if lang=='ru' else 'check total')
            el('scheme-activation').blur()
            click('scheme-save')
            el('scheme-version="1"').wait_for()
            click('start-toggle')
            click('start-enabled')
            el('start-widget').check()
            click('start-save')
            el('start-saved').wait_for()
            click('start-toggle')
            click('scheme-back')
            click('nav=home')
            el('tile=quick').evaluate("e=>e.scrollIntoView({block:'center'})")
            el('version').wait_for()
            shot('links')
            click('version')
            el('scheme-version="1"').wait_for()
            assert not el('run-result').count()
            click('scheme-back')
            click('nav=home')
            click('start-button')
            el('start-origin=widget').wait_for()
            el('run-result=ok').wait_for()
            assert '297400' in ''.join(x for x in el('run-value=sum').inner_text() if x.isdigit())
            click('nav=home')
            send('call')
            p.locator('[data-home][data-profile-id=call]').wait_for()
            for key in ['start-button','quick-selection','open-run','open-orders','version']:
                assert not el(key).count()
            click('nav=chat')
            assert not p.locator('.sel').count()
            selected('83','Private note 83')
            assert not p.locator('.sel').count()
            send('resume')
            click('nav=home')
            p.locator('[data-home][data-profile-id=work]').wait_for()
            click('nav=chat')
            assert not p.locator('.sel').count()
            assert not errors,errors
            print('Run, gap, exact journal, selection, version, single execution and privacy passed',lang,width)
        except Exception:
            print('Page errors',errors[:3])
            p.screenshot(path=OUTPUT/f'results-problem-{width}.png',animations='disabled')
            raise
        finally:
            p.close()


if __name__ == '__main__':
    main(check)
