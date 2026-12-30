"""A repeatable CPU / memory / disk trace. No local process enumeration."""
from figure_check import main,OUTPUT


def check(browser,url):
    for lang,w,h in [('ru',1410,900),('en',1040,730),('ru',760,620),('en',600,480)]:
        page=browser.new_page(viewport={'width':w,'height':h},reduced_motion='reduce')
        errors=[]
        page.on('pageerror',lambda e:errors.append(str(e)))
        page.set_default_timeout(9000)
        page.goto(f"{url}?mock=home&window&lang={lang}&load",timeout=55000)
        page.locator('[data-home] canvas[data-ready=yes]').first.wait_for(timeout=50000)
        page.locator('[data-add-widget]').click()
        page.locator('[data-add-key=load]').click()
        page.locator('[data-open-chart]').click()
        page.locator('[data-watch-exe]').fill("Render.exe")
        page.locator('[data-start-watch]').click()
        page.locator('[data-delta]').wait_for()
        assert 'Render.exe' in page.locator('[data-workspace-sheet]').inner_text()
        assert page.locator('[data-chart="gpu"] path').count()==0
        assert page.locator('[data-chart="cpu"] path').count()>=1
        assert 'Render' not in page.locator('[data-tile="load"]').inner_text()
        page.screenshot(path=OUTPUT/f'load-{w}.png',animations='disabled')
        assert page.locator('[data-workspace-sheet] .inner').evaluate('s=>s.scrollWidth<=s.clientWidth+2')
        page.keyboard.press('Escape')
        page.locator('[data-profile]').select_option('call')
        page.locator('[data-home][data-profile-id="call"]').wait_for()
        page.locator('[data-open-chart]').click()
        page.locator('[data-private-chart]').wait_for()
        assert page.locator('[data-watch-exe]').count()==0
        assert "Render" not in page.locator('[data-workspace-sheet]').inner_text()
        assert not errors,errors
        print("Charts, gaps, comparison and call privacy OK",lang,w,h)
        page.close()


if __name__=='__main__':
    main(check)
