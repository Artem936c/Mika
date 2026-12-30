"""Run a saved demonstration on the browser bridge, without controlling any desktop."""
from figure_check import OUTPUT, main

def check(browser,url):
    for lang,w,h in [('ru',1410,900),('en',1040,730),('ru',760,620),('en',600,480)]:
        p=browser.new_page(viewport={'width':w,'height':h},reduced_motion='reduce')
        errors=[]
        p.on('pageerror',lambda e:errors.append(str(e)))
        p.set_default_timeout(10000)
        def el(s): return p.locator('[data-'+s+']').first
        def click(s): el(s).click()
        def photo(s):
            if s=='choice' and h<760:
                el('replay-panel').evaluate("t=>t.scrollIntoView({block:'start'})")
            else: el('scroll').evaluate('t=>t.scrollTo(0,0)')
            p.screenshot(path=OUTPUT/f'replay-{s}-{w}.png',animations='disabled')
            assert el('scroll').evaluate('s=>s.scrollWidth<=s.clientWidth+2')
        def pick():
            click('scheme-run')
            el('replay-window=p1').select_option('131')
            option=el('replay-window=p3').locator('option[value="131"]')
            assert option.evaluate("o=>o.disabled"), option.evaluate("o=>o.outerHTML")
            el('replay-window=p3').select_option('132')
            assert el('replay-start').is_disabled()
            el('replay-input=p2').select_option('3')
            el('replay-input=p4').fill('March.xlsx')
            assert el('replay-start').is_enabled()
        try:
            p.goto(f'{url}?mock=home&window&lang={lang}',timeout=55000)
            p.locator('[data-home] canvas[data-ready=yes]').first.wait_for(timeout=50000)
            click('nav=commands')
            p.evaluate("""()=>{
              const bridge=window.__TAURI_INTERNALS__,invoke=bridge.invoke.bind(bridge);
              window.calls=[];
              bridge.invoke=(cmd,a,o)=>{if(cmd.startsWith('replay_')||cmd==='flow_execute')window.calls.push([cmd,a?.request||a]);return invoke(cmd,a,o)}
            }""")
            click('demo-pick')
            click('demo-choice="31"')
            click('demo-choice="32"')
            click('demo-begin')
            el('demonstration=outside').wait_for()
            click('demo-end')
            el('demonstration=stopped').wait_for()
            click('demo-exclude="1"')
            click('scheme-demo')
            click('scheme-save')
            el('scheme-version="1"').wait_for()
            pick()
            photo('pick')
            click('replay-start')
            el('replay=occupied').wait_for()
            click('replay-replace')
            el('replay=choose').wait_for()
            assert el('replay-once').is_disabled() and not el('replay-remember').count()
            click('replay-option="2"')
            photo('choice')
            click('replay-once')
            el('replay=manual').wait_for()
            assert not el('replay-saved').count()
            click('replay-manual')
            el('replay=done').wait_for()
            click('run-close')
            el('scheme-version="1"').wait_for()
            pick()
            click('replay-start')
            click('replay-replace')
            click('replay-option="1"')
            click('replay-remember')
            el('replay-saved').wait_for()
            click('replay-prepare-copy')
            el('replay=review').wait_for()
            assert not el('replay-manual').count()
            photo('copy')
            click('replay-discard-copy')
            el('replay=manual').wait_for()
            click('replay-prepare-copy')
            click('replay-publish')
            el('replay=done').wait_for()
            el('replay-receipt=new').wait_for()
            photo('done')
            click('run-close')
            el('scheme-version="2"').wait_for()
            pick()
            click('replay-start')
            click('replay-replace')
            click('replay-verify-copy')
            el('replay=done').wait_for()
            el('replay-receipt=existing').wait_for()
            click('run-close')
            pick()
            click('replay-start')
            el('replay=occupied').wait_for()
            click('replay-stop')
            el('replay=error').wait_for()
            assert not el('replay-replace').count()
            click('run-close')
            click('scheme-run')
            click('replay-recover=s3')
            el('replay=proof').wait_for()
            assert not el('replay-start').count()
            calls=p.evaluate('window.calls')
            assert calls[-1][0]=='replay_verify',calls
            assert all(cmd=='replay_task' for cmd,_ in calls[:-1]),calls
            calls=calls[:-1]
            starts=[r for _,r in calls if r['action']=='begin']
            assert len(starts)==4 and all(r['windows']=={'p1':131,'p3':132} and r['inputs']=={'p2':'3','p4':'March.xlsx'} for r in starts)
            picks=[r['decision'] for _,r in calls if r.get('decision',{}).get('kind')=='choose']
            assert picks==[dict(kind='choose',number=2,remember=False),dict(kind='choose',number=1,remember=True)],picks
            assert sum(r.get('decision',{}).get('kind')=='publish' for _,r in calls)==1
            assert sum(r.get('decision',{}).get('kind')=='verify_copy' for _,r in calls)==1
            assert not any('March.xlsx' in str(r.get('decision')) for _,r in calls)
            assert any(r['action']=='close' for _,r in calls)
            assert not errors,errors
            print('Replay, occupied, manual, two choices, saved v2, reviewed copy, manual proof, stop',lang,w)
        except Exception:
            p.screenshot(path=OUTPUT/'replay-issue.png',animations='disabled')
            print(errors)
            raise
        finally:
            p.close()
if __name__=='__main__':
    main(check)
