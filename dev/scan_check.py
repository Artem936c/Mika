"""Local mixed PDF, one questioned amount, preview, retry and cancellation."""
from figure_check import main, OUTPUT


def check(browser, url):
    for lang, w, h in [('ru', 1410, 900), ('en', 1040, 730), ('ru', 760, 620), ('en', 600, 480)]:
        p = browser.new_page(viewport={'width': w, 'height': h}, reduced_motion='reduce')
        errors = []
        p.on('pageerror', lambda e: errors.append(str(e)))
        p.set_default_timeout(6000)
        p.goto(f'{url}?mock=home&window&lang={lang}&paper-scan', timeout=55000)
        p.locator('[data-home] canvas[data-ready=yes]').first.wait_for(timeout=50000)

        def el(s):
            return p.locator('[data-' + s + ']').first

        def shot(s):
            p.wait_for_timeout(75)
            assert el('scroll').evaluate('s=>s.scrollWidth<=s.clientWidth+1'), (w, s)
            p.screenshot(path=OUTPUT / f'scan-{s}-{w}.png', animations='disabled')

        el('nav=docs').click()
        el('paper-begin').click()
        el('paper-scan').click()
        el('scan-read').click()
        el('scan-page="2"').click()
        el('scan-missing').wait_for()
        assert not p.locator('[data-scan-read]').count()
        assert not el('scan-export').is_enabled()
        el('scan-cell="1-3"').click()
        el('scan-crop').wait_for()
        el('scan-zoom').click()
        assert el('scan-crop').evaluate('img=>img.complete&&img.naturalWidth>100')
        assert el('scan-mark').bounding_box()['width'] > 35
        assert '96 2ОО' in el('scan-original').inner_text()
        assert not el('scan-confirm').is_enabled()
        assert '96200' in ''.join(el('scan-arithmetic').inner_text().split())
        el('scan-value').fill('96 200')
        el('scan-value').scroll_into_view_if_needed()
        shot('question')
        if w == 1410:
            assert p.locator(".paper-files").bounding_box()["y"] >= 0
        el('scan-confirm').click()
        el('scan-verified').wait_for()
        el('scan-retry-warning').wait_for()
        assert '96 200' in el('scan-cell="1-3"').inner_text()
        assert not el('scan-export').is_enabled()
        el('scan-page="3"').click()
        el('scan-language').select_option('en')
        el('scan-retry').click()
        el('scan-export').wait_for()
        el('scan-page="2"').click()
        assert '96 200' in el('scan-cell="1-3"').inner_text()
        el('scan-format').select_option(index=1)
        el('scan-export').click()
        el('scan-ready').wait_for()
        shot('ready')
        el('copy-save').click()
        el('copy-saved').wait_for()
        assert '.csv' in el('copy-saved').inner_text()
        el('scan-file').select_option('2')
        el('scan-read').click()
        el('scan-shifted').wait_for()
        assert '?' in el('scan-shifted').inner_text()
        el('scan-invalid').wait_for()
        assert not el('scan-export').is_enabled()
        el('scan-file').select_option('1')
        assert not p.locator('[data-scan-ready]').count()
        el('scan-read').click()
        el('scan-no-language').wait_for()
        assert not el('scan-export').is_enabled()
        el('paper-end').click()
        el('paper-begin').wait_for()
        assert '96 200' not in el('papers').inner_text()
        assert not errors, errors
        p.close()
        print('Scan coverage, crop, one correction, retry, output and stop OK', lang, w)


if __name__ == '__main__':
    main(check)
