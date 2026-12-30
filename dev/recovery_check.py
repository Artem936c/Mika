"""No automatic re-open or replay of an interrupted monthly report."""
from figure_check import OUTPUT, main


def check(browser, url):
    for lang, w, h in [('ru', 1410, 900), ('en', 1040, 730), ('ru', 760, 620), ('en', 600, 480)]:
        page = browser.new_page(viewport={'width': w, 'height': h}, reduced_motion='reduce')
        errors = []
        page.on('pageerror', lambda e: errors.append(str(e)))
        page.set_default_timeout(4800)
        page.goto(f'{url}?mock=home&window&receipts&lang={lang}', timeout=55000)
        page.locator('[data-home] canvas[data-ready=yes]').first.wait_for(timeout=50000)

        def el(s):
            return page.locator('[data-' + s + ']').first

        def click(s):
            el(s).click()

        def shot(name):
            page.wait_for_timeout(140)
            page.screenshot(path=OUTPUT / f'history-{name}-{w}.png', animations='disabled')
            assert el('recovery').evaluate('e=>e.scrollWidth<=e.clientWidth+2')

        click('nav=docs')
        el('attempt-state=unknown').wait_for()
        assert not el('unverified-send').count()
        assert not el('verify="36"').count()
        click('verify="37"')
        el('proof=false').wait_for()
        assert el('history="37"').get_attribute('data-attempt-state') == 'unknown'
        shot('wrong')
        click('nav=orders')
        el('unverified-send').wait_for()
        assert not el('proof').count()
        click('verify="37"')
        el('proof=true').wait_for()
        assert el('history="37"').get_attribute('data-attempt-state') == 'confirmed'
        shot('checked')
        click('nav=docs')
        el('history-list').wait_for()
        assert el('history-list').get_attribute('aria-expanded') == 'false'
        click('history-list')
        assert not el('proof').count()
        el('paper-begin').wait_for()
        assert not errors, errors
        print('Uncertain, wrong folder, check, re-open, message privacy', lang, w)
        page.close()


if __name__ == '__main__':
    main(check)
