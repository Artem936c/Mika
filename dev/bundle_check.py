"""Exercise presentation of a readback. Rust tests own the actual files."""
from figure_check import OUTPUT, main


def check(browser, url):
    for lang, w, h in [('ru', 1410, 900), ('en', 1040, 730), ('ru', 760, 620), ('en', 600, 480)]:
        p = browser.new_page(viewport={'width': w, 'height': h}, reduced_motion='reduce')
        errors = []
        p.on('pageerror', lambda e: errors.append(str(e)))
        p.set_default_timeout(7000)
        p.goto(f'{url}?mock=home&window&lang={lang}', timeout=55000)
        p.locator('[data-home] canvas[data-ready=yes]').first.wait_for(timeout=50000)

        def el(s):
            return p.locator('[data-' + s + ']').first

        def click(s):
            el(s).click()

        def shot(s):
            p.wait_for_timeout(100)
            assert el('scroll').evaluate('s=>s.scrollWidth<=s.clientWidth+1'), (lang, w, s)
            p.screenshot(path=OUTPUT / f'bundle-{s}-{w}.png', animations='disabled')

        click('nav=docs')
        click('paper-begin')
        click('paper-sheet')
        el('paper-template').select_option('0')
        el('paper-year').fill('2026')
        el('paper-month').select_option('03')
        click('paper-check')
        el('paper-issue=period').wait_for()
        assert not el('bundle-build').count()
        click('paper-replace="2"')
        click('bundle-build')
        el('bundle-ready').wait_for()
        el('bundle').evaluate("s=>s.scrollIntoView({block:'start'})")
        assert '297400' in ''.join(el('bundle').inner_text().replace(',', '').split())
        shot('proof')
        click('bundle-file=docx')
        el('word-page').wait_for()
        click('bundle-file=pdf')
        assert '84 900' in el('word-page').inner_text()
        click('bundle-source="2"')
        el('paper-quote').wait_for()
        assert '96200' in el('paper-quote').inner_text()
        click('paper-hide')
        click('bundle-back')
        click('bundle-templates')
        el('bundle-fix').wait_for()
        el('bundle').evaluate("s=>s.scrollIntoView({block:'start'})")
        assert not el('bundle-save').count()
        assert '297 040' in el('bundle').inner_text()
        shot('fix')
        click('bundle-fix')
        el('bundle-ready').wait_for()
        click('bundle-file=pptx')
        assert '297 040' not in el('bundle').inner_text()
        assert 'Авторская заметка' in el('bundle').inner_text()
        el('bundle-slides').evaluate("s=>s.scrollIntoView({block:'center'})")
        shot('slides')
        click('bundle-save')
        click('bundle-another')
        el('bundle-done').wait_for()
        assert '(2)' in el('bundle-done').inner_text()
        assert not el('bundle-save').count()
        assert p.locator('[data-bundle-open]').count()==4
        click('bundle-open=pdf')
        el('bundle-launched=pdf').wait_for()
        shot('done')
        click('paper-end')
        el('paper-begin').wait_for()
        assert 'Центр' not in el('papers').inner_text()
        assert not errors, errors
        print('Four previews, source, correction, changed ticket, new folder and close OK', lang, w)
        p.close()


if __name__ == '__main__':
    main(check)
