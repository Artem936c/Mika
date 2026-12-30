"""Reference providers are simulated inside the development WebView."""
from figure_check import main, OUTPUT


def add(page, key):
    page.locator('[data-add-widget]').click()
    page.locator(f'[data-add-key="{key}"]').click()
    page.locator(f'[data-reference="{key}"]').click()


def check(browser, url):
    for lang, w, h in [('ru',1410,900),('en',1040,730),('ru',760,620),('en',600,480)]:
        page=browser.new_page(viewport={'width':w,'height':h},reduced_motion='reduce')
        errors=[]
        page.on("pageerror",lambda e: errors.append(str(e)))
        page.set_default_timeout(9500)
        page.goto(f"{url}?mock=home&window&lang={lang}&references",timeout=55000)
        page.locator('[data-home] canvas[data-ready=yes]').first.wait_for(timeout=50000)
        add(page,"weather")
        page.locator('[data-city]').fill("Paris")
        page.locator('[data-lookup]').click()
        page.locator('[data-city-option]').first.wait_for()
        assert page.locator('[data-city-option]').count()==2
        assert page.locator('[data-forecast]').is_disabled()
        page.locator('[data-city-option]').first.click()
        page.locator('[data-forecast]').click()
        page.locator('[data-alert]').click()
        page.locator('[data-alert][aria-pressed=true]').wait_for()
        assert '82%' in page.locator('[data-weather-details]').inner_text()
        page.screenshot(path=OUTPUT/f'weather-{w}.png',animations='disabled')
        assert page.locator('[data-workspace-sheet] .inner').evaluate('s=>s.scrollWidth<=s.clientWidth+2')
        page.keyboard.press('Escape')
        add(page,'rates')
        page.locator('[data-rates]').click()
        page.locator('[data-code]').select_option("XXX")
        page.locator('[data-amount]').fill('10')
        page.locator('[data-months]').fill('3')
        page.locator('[data-calculate]').click()
        result=page.locator('[data-formula]')
        result.wait_for()
        assert '100' in result.inner_text()
        assert '2400' in ''.join(c for c in result.inner_text() if c.isdigit())
        page.screenshot(path=OUTPUT/f'rates-{w}.png',animations='disabled')
        assert page.locator('[data-workspace-sheet] .inner').evaluate('s=>s.scrollWidth<=s.clientWidth+2')
        page.locator('[data-months]').fill('4')
        assert result.count()==0
        page.context.set_offline(True)
        page.locator('[data-offline]').first.wait_for()
        assert page.locator('[data-rates]').is_disabled()
        page.locator('[data-calculate]').click()
        result.wait_for()
        page.keyboard.press('Escape')
        page.locator('[data-reference="weather"]').click()
        page.locator('[data-weather-details]').wait_for()
        assert page.locator('[data-alert][aria-pressed=true]').count()==0
        assert page.evaluate('()=>!JSON.stringify(localStorage).includes("Paris")')
        assert not errors,errors
        print("City, interval, signal, nominal, offline, privacy OK",lang,w,h)
        page.close()


if __name__=='__main__':
    main(check)
