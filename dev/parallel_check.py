"""Two active tasks, one check, game notes, report selection and quiet mode."""
from figure_check import OUTPUT, main


def check(browser, url):
    for lang, width, height in [('ru',1410,900), ('en',1040,730), ('ru',760,620), ('en',600,480)]:
        p = browser.new_page(viewport={'width':width,'height':height},reduced_motion='reduce')
        errors=[]
        p.on('pageerror',lambda error: errors.append(str(error)))
        p.set_default_timeout(18000)
        def el(s):return p.locator('[data-'+s+']').first
        def click(s):el(s).click()
        def counts(expected):
            assert el('active-count').text_content()==str(expected)
            assert el('order-count').text_content()==str(expected)
        def shot(name):
            el('scroll').evaluate('el=>el.scrollTo(0,0)')
            p.screenshot(path=OUTPUT/f'parallel-{name}-{width}.png',animations='disabled')
            assert el('scroll').evaluate('e=>e.clientWidth+2>=e.scrollWidth')
            assert p.locator('main').first.evaluate('e=>e.clientWidth+2>=e.scrollWidth')
        def ask(scoped=False):
            if lang=='ru':
                text='В отчёт проекта только ошибки' if scoped else 'В отчёт только ошибки'
            else:
                text='Only errors in the project report' if scoped else 'Only errors in the report'
            el('input').fill(text)
            el('input').press('Enter')
        try:
            p.goto(f'{url}?mock=home&window&lang={lang}&parallel&runFixture=partial',timeout=95000)
            p.locator('[data-home] canvas[data-ready=yes]').first.wait_for(timeout=90000)
            p.evaluate("""()=>{
              const b=window.__TAURI_INTERNALS__, invoke=b.invoke.bind(b);
              window.counters={begin:0,stop:0,delivery:0};window.stale=false;
              b.invoke=async(name,args,...rest)=>{
                const r=await invoke(name,args,...rest);
                if(name==='task_route'){
                  window.counters.delivery++;
                  if(window.stale&&r)return {...r,target:{...r.target,run:'other'}};
                }
                if(name==='project_checks'&&args.request.action==='begin')window.counters.begin++;
                if(name==='stop'||name==='bg_job_stop'||name==='project_checks'&&args.request.action==='stop')window.counters.stop++;
                return r;
              }
            }""")
            click('nav=code')
            panel=p.locator('.project-scope').first
            panel.locator('.exercise select').select_option('rust')
            panel.locator('.exercise .bt').click()
            checks=el('code-checks')
            checks.get_by_role('checkbox').check()
            checks.locator('.start').click()
            p.wait_for_function("window.counters.begin===1")
            click('nav=games')
            click('game-practice="1"')
            note='Мой маршрут у маяка' if lang=='ru' else 'My route by the lighthouse'
            el('game-text').fill(note)
            ask()
            el('task-clarify=choose').wait_for()
            assert el('game-text').input_value()==note
            assert 'Festival.mov' not in p.locator('main').first.inner_text()
            assert 'hold_is_not_double' not in p.locator('main').first.inner_text()
            shot('question')
            click('choose-report="221"')
            el('task-clarify=errors').wait_for()
            assert el('game-text').input_value()==note
            click('chosen-open')
            review=el('review')
            review.wait_for()
            assert review.locator('.list button').count()==1
            assert 'hold_is_not_double' in review.locator('.list').inner_text()
            click('nav=orders')
            el('assignment-board').wait_for()
            el('assignment-game').wait_for()
            el('task-run="221"').wait_for()
            assert note not in el('assignment-board').inner_text()
            assert el('assignment="12"').count()==1 and el('assignment="14"').count()==1
            counts(5)
            shot('board')
            el('assignment="14"').locator('.stop').click()
            el('assignment="14"').wait_for(state='hidden')
            assert el('assignment="12"').count()==1 and el('assignment-game').count()==1
            counts(4)
            ask(True)
            el('task-clarify=errors').wait_for()
            click('task-dismiss')
            click('assignment-open-game')
            assert el('game-text').input_value()==note
            click('nav=orders')
            click('assignment-end-game')
            el('game-leave').wait_for()
            assert el('game-text').input_value()==note
            click('game-discard')
            el('game-form').wait_for()
            click('nav=orders')
            el('assignment-game').wait_for(state='hidden')
            el('task-run="221"').wait_for()
            counts(3)
            p.evaluate("window.dispatchEvent(new CustomEvent('mika-job-test',{detail:'complete'}))")
            ask()
            click('choose-report="21"')
            el('task-clarify=batchErrors').wait_for()
            el('journal-id="21"').locator('li[data-seq="2"]').wait_for()
            assert el('journal-id="21"').locator('li').count()==1
            shot('errors')
            click('task-filter-all="21"')
            el('journal-id="21"').locator('li[data-seq="1"]').wait_for()
            assert el('journal-id="21"').locator('li').count()==2
            p.evaluate("window.stale=true")
            ask(True)
            el('task-clarify=changed').wait_for()
            assert p.evaluate('window.counters')=={'begin':1,'stop':0,'delivery':4}
            p.evaluate("window.dispatchEvent(new CustomEvent('mika-job-test',{detail:'call'}))")
            el('assignment-board').wait_for(state='hidden')
            el('task-clarify').wait_for(state='hidden')
            assert 'Festival.mov' not in p.locator('main').first.inner_text()
            assert not errors,errors
            print('parallel tasks, exact report, no restart, retained notes, single cancel, stale choice, call',lang,width)
        except Exception:
            p.screenshot(path=OUTPUT/f'parallel-problem-{width}.png',animations='disabled')
            print(errors, p.locator('body').inner_text()[-570:])
            raise
        finally:
            p.close()


if __name__=='__main__':
    main(check)
