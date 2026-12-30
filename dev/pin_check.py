"""A pinned tile has no command entry, tool metadata or private fallback."""
from figure_check import main,OUTPUT


def test(browser,url):
    for lang,size in [('ru',(356,225)),('en',(224,144))]:
        page=browser.new_page(viewport={'width':size[0],'height':size[1]})
        page.set_default_timeout(12000)
        errors=[]
        page.on("pageerror",lambda e:errors.append(str(e)))
        try:
            page.goto(url+f'?mock=home&view=desk&lang={lang}',timeout=40000)
            tile=page.locator('[data-pin-frame=live]')
            tile.wait_for(timeout=35000)
            assert '47' in tile.inner_text()
            assert page.locator('[data-input]').count()==0
            assert tile.evaluate('e=>e.scrollWidth<=e.clientWidth+1')
            page.screenshot(path=OUTPUT/f'desktop-{lang}.png')
            for change,expected in [('quiet','masked'),('bad','offline'),('back','live')]:
                page.evaluate("v=>dispatchEvent(new CustomEvent('mika-desk-test',{detail:v}))",change)
                pane=page.locator(f'[data-pin-frame={expected}]')
                pane.wait_for()
                if expected!='live':
                    assert 'PRIVATE' not in pane.evaluate('e=>e.outerHTML')
                    assert '47' not in pane.inner_text()
            page.locator('[data-reveal]').click()
            page.locator('[data-unpin]').click()
            assert page.evaluate("()=>window.pinActs")==['show','unpin']
            assert not errors,errors
            print('Desktop widget',lang,'live, call, bad data, restore, reveal and detach')
        finally:
            page.close()


if __name__=='__main__':
    main(test)
