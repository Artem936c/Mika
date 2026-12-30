"""Narrow message review with fake sources, no external I/O or real accounts."""
from figure_check import main, OUTPUT


def check(browser, url):
    for lang, w, h in [('ru',1410,900),('en',1040,730),('ru',760,620),('en',600,480)]:
        p=browser.new_page(viewport={'width':w,'height':h},reduced_motion='reduce')
        errors=[]
        p.on('pageerror',lambda e:errors.append(str(e)))
        p.set_default_timeout(9000)
        p.goto(f"{url}?mock=home&window&lang={lang}&inbox-review",timeout=55000)
        p.locator('[data-home] canvas[data-ready=yes]').first.wait_for(timeout=50000)
        p.locator('[data-review-open]').first.click()
        sheet=p.locator('dialog[data-workspace-sheet]')
        p.locator('[data-begin-review]').click()
        p.locator('[data-pick-telegram]').click()
        p.locator('[data-choose="1"]').click()
        p.locator('[data-choose="3"]').click()
        p.locator('[data-auth-client]').fill('a43b37a0-208b-4f5a-a9df-47925eae11c4')
        p.locator('[data-connect-mail]').click()
        p.locator('[data-pick-outlook]').click()
        p.locator('[data-choose="2"]').click()
        p.screenshot(path=OUTPUT/f'inbox-sources-{w}.png',animations='disabled')
        p.locator('[data-list-review]').click()
        assert p.locator('[data-question]').count()==3
        p.locator('[data-confirm-pair]').first.click()
        assert p.locator('[data-question]').count()==2
        p.locator('[data-source-message="21"]').click()
        p.locator('[data-show-original]').click()
        p.locator('[data-full-text]').wait_for()
        assert 'REL-24' in p.locator('[data-full-text]').inner_text()
        p.locator('[data-show-original]').click()
        p.locator('[data-prepare-reply]').click()
        p.locator('[data-reply-text]').fill('Черновик для REL-24')
        p.locator('[data-save-reply]').click()
        p.locator('[data-review-draft]').wait_for()
        assert p.locator('[data-send-reply]').is_disabled()
        assert 'REL-24' not in p.locator('[data-tile=inbox]').first.inner_text()
        p.screenshot(path=OUTPUT/f'inbox-{w}.png',animations='disabled')
        assert sheet.locator('.inner').evaluate('s=>s.scrollWidth<=s.clientWidth+2')
        p.locator('[data-review-sources]').click()
        p.locator('[data-revoke="2"]').click()
        p.locator('[data-list-review]').click()
        assert p.locator('[data-review-draft]').count()==0
        assert 'alex@example.org' not in sheet.inner_text()
        p.locator('[data-question]').filter(has_text='REL-24').first.click()
        p.locator('[data-inbox-task]').click()
        p.locator('[data-plan-save]').click()
        p.locator('[data-plan-saved]').wait_for()
        p.locator('[data-prepare-reply]').click()
        p.locator('[data-reply-text]').fill('Сверю сроки')
        p.locator('[data-save-reply]').click()
        p.locator('[data-voice-draft]').wait_for()
        assert p.locator('[data-send-reply]').is_enabled()
        p.locator('[data-send-reply]').click()
        p.locator('[data-review-draft]').wait_for(state='detached')
        assert p.locator('[data-send-reply]').count()==0
        assert p.locator('[data-prepare-reply]').count()==0
        p.keyboard.press('Escape')
        p.locator('[data-profile]').select_option('call')
        p.locator('[data-home][data-profile-id="call"]').wait_for()
        assert p.locator('[data-review-open]').count()==0
        assert 'REL-24' not in p.locator('[data-home]').inner_text()
        assert not errors,errors
        print('Sources, merge, original, draft revocation, task and call OK',lang,w,h)
        p.close()


if __name__=='__main__':
    main(check)
