"""Check launch sheets, provenance, setup and profile privacy on the mock desktop."""
from figure_check import main, OUTPUT

def check(browser,url):
    for lang,w,h in [('ru',1410,900),('en',1040,730),('ru',760,620),('en',600,480)]:
        p=browser.new_page(viewport={'width':w,'height':h},reduced_motion='reduce')
        errors=[]
        p.on('pageerror',lambda e:errors.append(str(e)))
        p.set_default_timeout(9000)
        def el(s):
            return p.locator('[data-'+s+']').first
        def click(s):
            el(s).click()
        def proof(key):
            assert el('scroll').evaluate('s=>s.scrollWidth<=s.clientWidth+2')
            p.screenshot(path=OUTPUT/f'start-{key}-{w}.png',animations='disabled')
        try:
            p.goto(f'{url}?mock=home&window&lang={lang}&triggerEvents',timeout=55000)
            p.locator('[data-home] canvas[data-ready=yes]').first.wait_for(timeout=50000)
            click('nav=commands')
            click('scheme-template="sum"')
            click('scheme-params')
            el('scheme-input="p1"').fill('128400; 96200; 72800')
            el('scheme-input="p1"').blur()
            click('scheme-settings')
            el('scheme-activation').fill('итоги месяца' if lang=='ru' else 'monthly totals')
            el('scheme-activation').blur()
            click('scheme-save')
            el('scheme-version="1"').wait_for()
            click('start-toggle')
            click('start-enabled')
            click('start-say')
            click('start-key')
            p.wait_for_timeout(140)
            p.keyboard.press('Control+Alt+F8')
            assert 'F8' in el('start-key').inner_text()
            click('start-schedule')
            el('start-time').fill('09:15')
            el('start-event').select_option('failed')
            click('start-save')
            el('start-saved').wait_for()
            proof('settings')
            click('start-toggle')
            click('scheme-back')
            el('start-offers').wait_for()
            proof('suggested')
            click('start-review')
            el('start-origin=clock').wait_for()
            assert el('run-start').is_visible() and not el('run-result').count()
            click('start-wait=clock')
            el('run-stop').wait_for()
            click('run-stop')
            p.wait_for_timeout(1060)
            assert not el('run-result').count()
            click('run-close')
            click('scheme-back')
            assert not el('start-offers').count()
            click('nav=home')
            click('add-widget')
            click('add-key=quick')
            el('start-button').wait_for()
            click('start-button')
            el('start-origin=widget').wait_for()
            el('run-result=ok').wait_for()
            value=''.join(x for x in el('run-value=sum').inner_text() if x.isdigit())
            assert value.startswith('297400'),value
            proof('widget')
            for i,kind in enumerate(['voice','chat','shortcut'],1):
                click('run-close')
                click('scheme-back')
                await_path='/src/lib/flows/starts.svelte.ts'
                p.evaluate("async ([path,id])=>{await (await import(path)).starts.receive(id)}",[await_path,i])
                el('start-origin='+kind).wait_for()
                el('run-result=ok').wait_for()
            click('run-close')
            click('start-toggle')
            assert el('start-enabled').is_checked()
            click('start-enabled')
            click('start-save')
            el('start-saved').wait_for()
            click('nav=home')
            el('tile=quick').wait_for()
            assert not el('start-button').count()
            click('nav=commands')
            click('start-toggle')
            click('start-forget')
            click('start-forget')
            el('start-options').wait_for(state='hidden')
            click('scheme-back')
            assert el('scheme-open').count()==1
            assert not errors,errors
            print('4 origins, event settings, offer, cancellation, disable',lang,w)
        except Exception:
            print(errors)
            p.screenshot(path=OUTPUT/'start-issue.png',animations='disabled')
            raise
        finally:
            p.close()
if __name__=='__main__':
    main(check)
