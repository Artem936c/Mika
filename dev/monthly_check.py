"""Choose a monthly recipe, then a new period, files and output on each run."""
from figure_check import main, OUTPUT


def check(browser, url):
    for lang, width, height in [('ru', 1410, 900), ('en', 1040, 730), ('ru', 760, 620), ('en', 600, 480)]:
        page = browser.new_page(viewport={'width': width, 'height': height}, reduced_motion='reduce')
        errors = []
        page.on('pageerror', lambda failure: errors.append(str(failure)))
        page.set_default_timeout(18000)
        page.goto(f'{url}?mock=home&window&lang={lang}', timeout=105000)
        page.locator('[data-home] canvas[data-ready=yes]').first.wait_for(timeout=105000)

        def item(key):
            return page.locator('[data-' + key + ']').first

        def click(key):
            item(key).click()

        click('nav=docs')
        click('paper-monthly')
        assert item('paper-monthly-open').count() == 0
        click('paper-monthly-create')
        click('scheme-save')
        item('scheme-version="1"').wait_for()
        click('nav=docs')
        click('paper-monthly')
        click('paper-monthly-open')
        item('run-report-period').wait_for()
        assert item('run-report-period').input_value() == ''
        click('run-report-recipe')
        body = item('run-report-recipe').inner_text()
        assert all(cell in body for cell in ('A4', 'B4', 'C4', 'XLSX', 'DOCX', 'PPTX', 'PDF'))
        assert item('run-report-start').is_disabled()
        assert item('paper-file').count() == 0
        item('run-report-period').select_option('3')
        item('run-report-year').fill('2026')
        page.screenshot(path=OUTPUT / f'monthly-plan-{width}.png', animations='disabled')
        click('run-report-start')
        item('paper-template').select_option('0')
        click('paper-check')
        item('paper-issue=period').wait_for()
        click('paper-replace="2"')
        item('bundle-ready').wait_for()
        click('bundle-save')
        click('bundle-another')
        item('bundle-done').wait_for()
        click('paper-end')
        click('paper-monthly')
        page.screenshot(path=OUTPUT / f'monthly-repeat-{width}.png', animations='disabled')
        click('paper-monthly-open')
        item('run-report-period').wait_for()
        assert item('run-report-period').input_value() == ''
        item('run-report-period').select_option('4')
        item('run-report-year').fill('2026')
        click('run-report-start')
        item('paper-command').wait_for()
        assert item('paper-month').input_value() == '04'
        assert item('paper-template').evaluate('s => s.selectedIndex') == 0
        for old in ('bundle-done', 'paper-total', 'paper-issue', 'paper-quote'):
            assert item(old).count() == 0, old
        click('paper-end')
        if width == 1410:
            click('paper-begin')
            click('paper-sheet')
            item('paper-month').select_option('03')
            item('paper-year').fill('2026')
            item('paper-template').select_option('0')
            click('paper-check')
            click('paper-replace="2"')
            item('paper-total').wait_for()
            click('paper-monthly-create')
            item('scheme-save').wait_for()
            assert item('scheme-save').is_enabled()
            click('scheme-save')
            item('scheme-version="1"').wait_for()
            click('nav=docs')
            click('paper-end')
            click('paper-monthly')
            page.locator('[data-paper-monthly-open]').nth(1).wait_for()
            assert page.locator('[data-paper-monthly-open]').count() == 2
        assert item('scroll').evaluate('s => s.scrollWidth <= s.clientWidth + 2')
        assert not errors, errors
        print('Explicit monthly offer, recipe, fresh picker and cleared state', lang, width, flush=True)
        page.close()


if __name__ == '__main__':
    main(check)
