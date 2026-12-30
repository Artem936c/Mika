"""Two changes of route and a loop bound without a single IPC execution."""
from figure_check import main, OUTPUT

def check(browser,url):
    for lang,w,h in [('ru',1410,900),('en',1040,730),('ru',760,620),('en',600,480)]:
        p=browser.new_page(viewport={'width':w,'height':h},reduced_motion='reduce')
        errors=[]
        p.on('pageerror',lambda e:errors.append(str(e)))
        p.set_default_timeout(9000)
        def el(s):return p.locator('[data-'+s+']').first
        def click(s):el(s).click()
        def step(n):return el('trial-step=s'+str(n))
        def fail(n):step(n).locator('[data-trial-select=false]').click()
        try:
            p.goto(f'{url}?mock=home&window&lang={lang}',timeout=55000)
            p.locator('[data-home] canvas[data-ready=yes]').first.wait_for(timeout=50000)
            click('nav=commands')
            p.evaluate("""()=>{
              const bridge=window.__TAURI_INTERNALS__,invoke=bridge.invoke.bind(bridge);
              window.calls=[];
              bridge.invoke=(cmd,a,o)=>{if(cmd.startsWith('flow_'))window.calls.push([cmd,a?.request?.action]);return invoke(cmd,a,o)}
            }""")
            click('scheme-template="report"')
            click('scheme-trial')
            click('trial-simulate')
            el('trial-end=end').wait_for()
            assert not step(5).count()
            el('trial-skipped=s5').wait_for()
            fail(1)
            step(5).wait_for()
            assert step(3).count()
            fail(3)
            el('trial-end=stop').wait_for()
            el('trial-skipped=s4').wait_for()
            assert not step(4).count()
            el('scroll').evaluate('el=>el.scrollTo(0,0)')
            p.screenshot(path=OUTPUT/f'trial-failed-{w}.png',animations='disabled')
            click('trial-reset')
            el('trial-end=end').wait_for()
            el('trial-skipped=s5').wait_for()
            click('scheme-close-trial')
            click('scheme-back')
            p.locator('.studio .bar.warn button.danger').first.click()
            click('scheme-template="contact"')
            click('scheme-trial')
            click('trial-simulate')
            attempts=step(1).locator('select')
            attempts.select_option('4')
            assert attempts.input_value()=='4'
            fail(1)
            el('trial-end=stop').wait_for()
            assert attempts.input_value()=='12'
            assert attempts.is_disabled()
            assert not step(2).count()
            assert el('scroll').evaluate('s=>s.scrollWidth<=s.clientWidth+2')
            log=p.evaluate('window.calls')
            assert all(cmd=='flow_library' and key in ('trial','check','list') for cmd,key in log),log
            assert sum(key=='trial' for cmd,key in log)>=7,log
            assert not errors,errors
            print('Recovery route, failed write, skipped step, 4th attempt, exhaustion, no execution',lang,w)
        except Exception:
            p.screenshot(path=OUTPUT/'trial-issue.png',animations='disabled')
            raise
        finally:
            p.close()

if __name__=='__main__':
    main(check)
