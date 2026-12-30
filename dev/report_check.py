"""Home and chat must reference one active workbook and never keep it after stop."""
from figure_check import OUTPUT, main


def check(browser, url):
    for lang, w, h in [('ru', 1410, 900), ('en', 1040, 730), ('ru', 760, 620), ('en', 600, 480)]:
        p = browser.new_page(viewport={'width': w, 'height': h}, reduced_motion='reduce')
        errors = []
        p.on('pageerror', lambda e: errors.append(str(e)))
        p.set_default_timeout(7400)
        p.goto(f'{url}?mock=home&window&lang={lang}&report-change', timeout=55000)
        p.locator('[data-home] canvas[data-ready=yes]').first.wait_for(timeout=50000)

        def el(s):
            return p.locator('[data-' + s + ']').first

        def click(s):
            el(s).click()

        def shot(s):
            p.wait_for_timeout(100)
            p.screenshot(path=OUTPUT / f'report-{s}-{w}.png', animations='disabled')

        def digits(s):
            return ''.join(c for c in el(s).inner_text() if c.isdigit())

        click('add-widget')
        click('add-key=report')
        click('nav=docs')
        click('paper-begin')
        click('paper-sheet')
        el('paper-template').select_option('0')
        el('paper-year').fill('2026')
        el('paper-month').select_option('03')
        click('paper-check')
        el('paper-issue=period').wait_for()
        click('nav=home')
        el('report-open').wait_for()
        assert 'B4' in el('tile=report').inner_text()
        assert '297400' not in digits('tile=report')
        click('open-issue')
        el('paper-quote').wait_for()
        assert '21.02.2026' in el('paper-quote').inner_text()
        click('paper-hide')
        click('nav=home')
        click('report-open')
        click('paper-replace="2"')
        click('bundle-build')
        el('bundle-ready').wait_for()
        click('nav=home')
        el('report-open').wait_for()
        assert '297400' in digits('tile=report')
        el('tile=report').evaluate("s=>s.scrollIntoView({block:'center'})")
        shot('tile')
        click('open-sources')
        assert el('source-file="2"').is_visible()
        assert '96200' in digits('source-file="2"')
        shot('origins')
        click('source-file="2"')
        el('paper-quote').wait_for()
        assert '96200' in digits('paper-quote')
        click('paper-hide')
        click('nav=chat')
        el('report-chat').wait_for()
        assert '297400' in digits('report-chat')
        click('report-proof')
        el('report-rows').wait_for()
        assert '96200' in digits('report-rows')
        shot('proof')
        click('report-line="2"')
        el('paper-quote').wait_for()
        assert '96200' in digits('paper-quote')
        click('paper-hide')
        click('nav=home')
        el('report-open').wait_for()
        p.evaluate("window.dispatchEvent(new Event('mika:mock-new-source'))")
        p.wait_for_function("!document.querySelector('[data-tile=report]').innerText.replace(/\\D/g,'').includes('297400')", timeout=9000)
        click('report-open')
        el('paper-issue=revision').wait_for()
        assert not el('bundle-save').count()
        click('paper-end')
        click('nav=home')
        assert '297400' not in digits('tile=report')
        click('nav=chat')
        assert not el('report-chat').count()
        assert not errors, errors
        print('One report across documents, home, chat, stale source and end', lang, w)
        p.close()


if __name__ == '__main__':
    main(check)
