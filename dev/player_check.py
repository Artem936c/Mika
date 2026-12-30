"""Audio transport and call selection. No native mixer or audio playback."""
from figure_check import main,OUTPUT


def check(browser,url):
    for lang,w,h in [('ru',1410,900),('en',1040,730),('ru',760,620),('en',600,480)]:
        page=browser.new_page(viewport={'width':w,'height':h},reduced_motion='reduce')
        errors=[]
        page.on('pageerror',lambda e:errors.append(str(e)))
        page.set_default_timeout(9500)
        page.goto(f"{url}?mock=home&window&lang={lang}&mix",timeout=60000)
        page.locator('[data-home] canvas[data-ready=yes]').first.wait_for(timeout=50000)
        page.locator('[data-add-widget]').click()
        page.locator('[data-add-key=player]').click()
        page.locator('[data-open-player]').click()
        page.locator('[data-stream="2"]').wait_for()
        assert page.locator('[data-music-level]').count()==0
        page.locator('[data-stream="2"]').click()
        page.locator('[data-shared]').wait_for()
        assert page.locator('[data-start-call]').count()==0
        page.locator('[data-stream="0"]').click()
        page.locator('[data-media="pause"]').click()
        page.locator('[data-media="play"]').wait_for()
        page.locator('[data-media="next"]').click()
        page.locator('[data-stream="0"]').click()
        page.locator('[data-music-level]').fill('28')
        page.screenshot(path=OUTPUT/f'player-{w}.png',animations='disabled')
        assert page.locator('[data-workspace-sheet] .inner').evaluate('s=>s.scrollWidth<=s.clientWidth+2')
        page.locator('[data-start-call]').click()
        page.locator('[data-home][data-profile-id="call"]').wait_for()
        assert 'Spotify' not in page.locator('.workspace').inner_text()
        page.locator('[data-profile]').select_option('work')
        page.locator('[data-home][data-profile-id="work"]').wait_for()
        page.locator('[data-open-player]').click()
        page.locator('[data-stream="0"]').click()
        assert page.locator('[data-music-level]').input_value()=='83'
        page.locator('[data-stream="1"]').click()
        assert page.locator('[data-music-level]').input_value()=='64'
        assert not errors,errors
        print('Player choices, targeted controls and profile OK',lang,w,h)
        page.close()


if __name__=='__main__':
    main(check)
