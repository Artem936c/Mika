"""Desktop home, layout, privacy and command entry. No real window or external services."""
from figure_check import main, OUTPUT


def check(browser, url):
    for lang, w, h in [('ru',1440,900),('en',1120,720),('ru',800,600),('en',620,460)]:
        page=browser.new_page(viewport={'width':w,'height':h})
        errors=[]
        page.add_init_script("""window.desks=[];
           addEventListener('mika-pins',e=>desks.push(e.detail))""")
        page.on('pageerror',lambda e:errors.append(str(e)))
        page.set_default_timeout(8000)
        try:
            page.goto(f"{url}?mock=home&window&lang={lang}&mic&runFixture=partial",timeout=60000)
            page.locator('[data-home] canvas[data-ready=yes]').first.wait_for(timeout=45000)
            assert page.locator('[data-tile]').count()==3
            assert page.locator('[data-tile="inbox"]').first.is_visible()
            assert page.locator('[data-tile="inbox"] [data-state=unlinked]').count()==1
            page.wait_for_timeout(400)
            page.screenshot(path=OUTPUT/f'home-{lang}-{w}.png',animations='disabled')
            assert page.locator('[data-scroll]').evaluate("s=>s.scrollWidth<=s.clientWidth+2")
            page.locator('[data-add-widget]').click()
            page.locator('[data-add-key="runs"]').wait_for()
            assert page.locator('[data-add-key]').count()==16
            if w==1440:
                page.screenshot(path=OUTPUT/'catalog-ru.png',animations='disabled')
            page.locator('[data-add-key="runs"]').click()
            tile=page.locator('[data-tile="runs"]')
            tile.locator('[data-job-widget="running"]').wait_for()
            assert '47' in tile.inner_text()
            tile.locator('[data-edit]').click()
            page.locator('[data-size="L"]').click()
            page.locator('[data-earlier]').click()
            page.locator('[data-pin]').click()
            page.locator('[data-through]').click()
            page.locator('[data-finish-edit]').click()
            assert tile.get_attribute('data-size')=='L'
            assert tile.get_attribute('data-pinned')=='true'
            page.wait_for_function("()=>window.desks.at(-1)?.[0]?.entry?.through")
            assert page.evaluate("()=>window.desks.at(-1).length")==1
            assert "SECRET" not in page.evaluate("()=>JSON.stringify(window.desks)")
            page.reload(timeout=45000)
            tile.wait_for(timeout=20000)
            assert tile.get_attribute('data-size')=='L'
            assert page.locator('[data-tile]').nth(2).get_attribute('data-tile')=='runs'
            assert page.locator('[data-scroll]').evaluate("s=>s.scrollWidth<=s.clientWidth+2")
            tile.locator('[data-edit]').click()
            page.locator('[data-hide-widget]').click()
            tile.wait_for(state='detached')
            page.locator('[data-profile]').select_option('call')
            page.locator('[data-home][data-profile-id=call]').wait_for()
            assert 'SECRET' not in page.locator('[data-home]').evaluate("e=>e.outerHTML")
            page.locator('[data-profile]').select_option('work')
            page.locator('[data-home][data-profile-id=work]').wait_for()
            page.keyboard.press("Control+k")
            box=page.locator('[data-switcher] input')
            box.fill('поручения' if lang=='ru' else 'assignments')
            box.press('Enter')
            page.locator('[data-page=orders]').wait_for()
            page.locator('[data-nav=home]').click()
            cmd=page.locator('[data-input]')
            cmd.fill('Мика, открой часы')
            cmd.press("Enter")
            page.locator('.cbar').wait_for()
            page.locator('[data-nav=home]').click()
            page.locator('[data-home]').wait_for()
            assert not errors,errors
            print('Home OK',lang,w,h)
        except Exception:
            print(errors[:5],page.locator('body').inner_text()[:360])
            page.screenshot(path=OUTPUT/f'bad-home-{lang}-{w}.png',animations='disabled')
            raise
        finally:
            page.close()


if __name__=='__main__':
    main(check)
