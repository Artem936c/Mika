"""Clean install, navigating between windows and permission interruption."""
from figure_check import main,OUTPUT


def check(browser,url):
    page=browser.new_page(viewport={'width':1160,'height':770})
    errors=[]
    page.on('pageerror',lambda e:errors.append(str(e)))
    page.set_default_timeout(10000)
    try:
        page.goto(url+'?mock=home&window&welcome',timeout=50000)
        page.locator('.wel .local button').wait_for(timeout=40000)
        page.locator('.wel .local button').click()
        page.locator('[data-home]').wait_for()
        assert "Локально" in page.locator('.presence').inner_text()
        for section in ['pc','orders','widgets','commands','docs','code','games','notes','chat','home']:
            page.locator(f'[data-nav={section}]').click()
            page.locator(f'[data-page={section}]').wait_for()
        page.locator('[data-input]').fill("Завершу позже")
        page.locator('[data-nav=persona]').click()
        page.locator('.pers').wait_for()
        page.keyboard.press('Escape')
        page.locator('[data-home]').wait_for()
        assert page.locator('[data-input]').input_value()=='Завершу позже'
        page.locator('[data-add-widget]').click()
        page.locator('dialog[open]').wait_for()
        page.evaluate("()=>dispatchEvent(new CustomEvent('mika-home-test',{detail:'incoming'}))")
        page.locator('.access-layer .bt.no').wait_for()
        assert page.locator('.shell').get_attribute('inert') is not None
        page.screenshot(path=OUTPUT/'home-confirm.png',animations='disabled')
        page.locator('.access-layer .bt.no').click()
        page.locator('.access-layer').wait_for(state='detached')
        page.evaluate("()=>dispatchEvent(new CustomEvent('mika-home-test',{detail:'draft'}))")
        page.locator('[data-page=chat]').wait_for()
        page.keyboard.press("Alt+Home")
        assert page.locator('[data-input]').input_value()=='Завершу позже проверку'
        assert not errors,errors
        print('Local onboarding, 10 sections, character settings, access and incoming voice draft OK')
    except Exception:
        print('ERRORS',errors[:3],page.locator("body").inner_text()[:200])
        page.screenshot(path=OUTPUT/'home-failed.png',animations='disabled')
        raise
    finally:
        page.close()


if __name__=='__main__':
    main(check)
