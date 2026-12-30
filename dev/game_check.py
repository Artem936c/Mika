"""Check the save selector and widget with a deterministic local fixture."""
from figure_check import OUTPUT, main


def check(browser, url):
    for lang, w, h in [('ru', 1410, 900), ('en', 1040, 730), ('ru', 760, 620), ('en', 600, 480)]:
        p = browser.new_page(viewport={'width': w, 'height': h}, reduced_motion='reduce')
        errors = []
        p.on('pageerror', lambda e: errors.append(str(e)))
        p.set_default_timeout(9000)
        private = w == 760
        p.goto(f'{url}?mock=home&window&lang={lang}' + ('&game-private' if private else '&game-changed'), timeout=55000)
        p.locator('[data-home] canvas[data-ready=yes]').first.wait_for(timeout=50000)

        def el(s):
            return p.locator('[data-' + s + ']').first

        def click(s):
            el(s).click()

        def finish_job(job_id):
            assert p.evaluate("""async id=>{
              const {jobFeed}=await import('/src/lib/widgetFeed.ts');
              const job={id,kind:'project_check',state:'done',title:'TEST_JOB_PRIVATE',live:false,share:100,
                text:'TEST_JOB_PRIVATE',mark:{run:'check-'+id,seq:1,updated_ms:Date.now(),counts:{passed:48,failed:0,total:48}}};
              return jobFeed.event({type:'bg_job_updated',job});
            }""",job_id)
            assert 'TEST_JOB_PRIVATE' not in el('games').inner_text()

        def shot(s):
            p.wait_for_timeout(120)
            p.screenshot(path=OUTPUT / f'game-{s}-{w}.png', animations='disabled')
            assert el('games').evaluate("n=>n.scrollWidth<=n.clientWidth+2"), (w, s)

        try:
            click('nav=games')
            el('game-form').wait_for()
            shot('pick')
            click('game-practice="1"')
            note='Фонарь у причала\nПроверить знак на берегу' if lang=='ru' else 'Lantern\nby the water'
            word=note.split()[0]
            el('game-text').fill(note)
            el('game-goal').fill('Reach the lighthouse' if lang == 'en' else 'Добраться до маяка')
            click('copy-cue')
            click('game-save')
            click('game-hint')
            first = el('game-reply=practice').inner_text()
            finish_job(91)
            assert el('game-mark=nudge').count() == 1
            shot('guide')
            click('game-hint')
            assert first == el('game-reply=practice').inner_text()
            click('game-next')
            el('game-confirm').wait_for()
            assert first == el('game-reply=practice').inner_text()
            click('game-once')
            el('game-mark=next').wait_for()
            assert first != el('game-reply=practice').inner_text()
            shot('detail')
            click('game-pin')
            el('game-text').fill('private draft')
            click('nav=home')
            tile = el('game-info')
            tile.wait_for()
            assert word in tile.inner_text() and 'private draft' not in tile.inner_text()
            click('game-open')
            click('game-practice="2"')
            click('game-discard')
            click('game-summary')
            assert not el('game-text').input_value()
            assert not el('game-goal').input_value()
            assert word not in el('games').inner_text()
            assert not el('game-mark').count()
            finish_job(92)
            click('game-hint')
            el('game-error=unknown').wait_for()
            shot('second')
            click('game-practice="1"')
            click('game-summary')
            assert word in el('game-recap').inner_text()
            click('game-hint')
            el('game-reply=note').wait_for()
            click('game-delete')
            click('game-erase')
            click('game-hint')
            el('game-error=unknown').wait_for()
            click('game-end')
            for key, value in [('name', 'Voyage'), ('profile', 'Alex'), ('slot', 'B'),
                               ('chapter', '5'), ('place', 'Landing')]:
                el('game-' + key).fill(value)
            click('game-start')
            el('game-text').fill('Try the road')
            if private:
                assert not el('game-look').count()
            else:
                label = 'Северная пристань' if lang=='ru' else 'North Pier'

                def sample():
                    click('game-look')
                    click('game-window')
                    click('game-zone=journal')
                    click('game-zone=map')
                    el('game-axis=x').press('ArrowLeft')
                    el('game-map').click()
                    el('game-label').fill('x')
                    assert el('game-read').is_disabled()
                    el('game-label').fill(label)
                    assert el('game-read').is_enabled()
                    shot('area')
                    click('game-read')
                    el('game-proof=pending').wait_for()
                    assert label in el('game-candidate').inner_text()
                    assert not el('game-reply').count() and not el('game-hint').count()

                sample()
                click('game-verify')
                el('game-error=changed').wait_for()
                assert not el('game-proof').count()
                sample()
                click('nav=home')
                tile.wait_for()
                assert label not in tile.inner_text()
                click('game-open')
                click('game-verify')
                el('game-proof=verified').wait_for()
                click('game-hint')
                reply=el('game-reply=screen')
                assert reply.inner_text().count(label)==1
                finish_job(93)
                shot('verified')
                click('nav=home')
                tile.wait_for()
                assert label in tile.inner_text() and 'TEST_JOB_PRIVATE' not in tile.inner_text()
                click('game-open')
                click('game-next')
                click('game-once')
                assert label in reply.inner_text()
                click('copy-label')
                assert el('game-text').input_value()=='Try the road\n'+label
                el('game-text').fill('Try the road')
                click('copy-cue')
                click('game-clear')
                assert not el('game-reply').count() and not el('game-proof').count()
                assert label not in el('games').inner_text()
            click('game-end')
            click('game-keep')
            el('game-list').select_option('0')
            el('game-chapter').fill('5')
            click('place-choice')
            click('game-start')
            assert el('game-text').input_value() == 'Try the road'
            click('game-end')
            assert not errors, errors
            print('Practice, depth, widget, switch, deletion, custom game, local screen', not private, lang, w)
        except Exception:
            print('Errors', errors, p.locator('body').inner_text()[-240:])
            p.screenshot(path=OUTPUT / f'game-failure-{w}.png', animations='disabled')
            raise
        finally:
            p.close()


if __name__ == '__main__':
    main(check)
