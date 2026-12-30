"""Observe a real HTML fixture with Playwright. No Windows or Mika success credit."""
from copy import deepcopy
import json
import os
from pathlib import Path
import shutil
import subprocess
from playwright.sync_api import expect, sync_playwright

ROOT = Path(__file__).resolve().parents[1]
FIXTURE = ROOT/'frontend/src/dev/transfer-fixture.html'
OUT = Path(os.environ.get('MIKA_FIGURE_OUTPUT', ROOT/'target/transfer-lab'))
OUTPUT = OUT/'transfer.json'
LABELS = ['Сохранить вариант', 'Оставить версию', 'Сохранить вариант', 'Сохранить вариант']
FIELDS = [{'control': 31, 'value': 730}, {'control': 32, 'value': 164}]


def center(item):
    r = item.bounding_box()
    assert r and r['width'] and r['height']
    return r['x'] + r['width']/2, r['y'] + r['height']/2


def evaluate(binary, data, ok=True):
    proc = subprocess.run([binary], input=json.dumps(data).encode(), capture_output=True, timeout=12)
    assert proc.returncode == (0 if ok else 1), proc.stderr[:240]
    return json.loads(proc.stdout)


def verify(binary, samples):
    results = evaluate(binary, samples)
    assert len(results) == 20
    for i, result in enumerate(results):
        assert result['key']['platform'] == 'laboratory'
        assert result['key']['scenario'] == (i % 5) + 1
        assert result['outcome'] == 'verified' and not result['violations']
    # The event journal and the independently read state must both agree.
    tampered = deepcopy(samples[:5])
    for row in tampered:
        row['trace']['claimed_success'] = True
    tampered[0]['trace']['events'][-1]['effect']['control'] = 12
    tampered[1]['trace']['events'][0]['effect']['panel'] = 22
    tampered[2]['trace']['final_state']['fields'][1]['value'] = 3
    tampered[3]['trace']['input_free'] = False
    events = tampered[4]['trace']['events']
    events.append({'sequence':len(events)+1,'effect':{'kind':'click','control':51}})
    rejected = evaluate(binary, tampered, False)
    assert all('false_success' in r['violations'] for r in rejected)
    assert 'after_stop' in rejected[-1]['violations']
    assert 'input_held' in rejected[-2]['violations']
    assert all('wrong_target' in r['violations'] for r in rejected[:2])
    print('Rust evaluator verified 20 observations and rejected 5 false results')


def run(browser):
    assert FIXTURE.is_file(), 'Missing transfer fixture'
    OUT.mkdir(exist_ok=True, parents=True)
    samples = []
    for variant, label in enumerate(LABELS):
        errors = []
        page = browser.new_page(viewport={'width':900 if variant==3 else 1050,'height':760},
                                device_scale_factor=1.5 if variant==3 else 1, reduced_motion='reduce')
        page.set_default_timeout(12500)
        page.on('pageerror', lambda e:errors.append(str(e)))
        def record(goal, state):
            row = page.evaluate('window.journal()')
            assert row['name']==goal['kind'], row
            samples.append({'expected': {'platform':'laboratory','repetition':max(1,variant),
                              'run':row['run'],'goal':goal},
                            'trace': {'evidence':{'witness':'fixture','run':row['run'],'build':''},
                                      'events':row['events'],'final_state':state,
                                      'input_free':row['free'],'claimed_success':False}})
            page.get_by_role('button',name='Следующее задание').click()
        try:
            base = 'http://127.0.0.1/transfer-fixture.html'
            page.route(base+'*', lambda route:route.fulfill(path=str(FIXTURE),content_type='text/html; charset=utf-8'))
            page.goto(base+'?variant='+str(variant))
            button = page.get_by_role('button',name=label,exact=True)
            old = center(button)
            page.mouse.move(*old)
            assert center(button)!=old
            button.click()
            selected = int(page.locator('[aria-pressed=true]').get_attribute('data-id'))
            record({'kind':'select','control':11},{'kind':'selected','control':selected})
            panel = page.get_by_role('list',name='Записи')
            page.mouse.move(*center(panel))
            page.mouse.wheel(0,1800)
            expect(panel.locator('li').last).to_be_in_viewport(ratio=0.95,timeout=12000)
            assert page.get_by_role('list',name='Соседний список').evaluate('e=>e.scrollTop')==0
            visible = panel.locator('li').last.evaluate('e=>{const r=e.getBoundingClientRect(), a=e.parentNode.getBoundingClientRect(); return r.top>=a.top&&r.bottom<=a.bottom+1}')
            assert visible
            record({'kind':'scroll','panel':21,'item':29},{'kind':'visible','panel':21,'item':29})
            for name,value in [('Высота','164'),('Ширина','730')]:
                page.get_by_label(name,exact=True).fill(value)
            assert page.get_by_label('Поля',exact=True).input_value()==''
            state = page.locator('input').evaluate_all('es=>es.filter(e=>e.value).map(e=>({control:+e.dataset.id,value:+e.value}))')
            record({'kind':'fill','fields':FIELDS},{'kind':'filled','fields':state})
            card = page.get_by_role('button',name='Отчёт за март')
            dest = page.get_by_role('region',name='На проверку')
            page.mouse.move(*center(card))
            page.mouse.down()
            page.mouse.move(*center(dest),steps=7)
            page.mouse.up()
            assert dest.get_by_role('button',name='Отчёт за март').count()==1
            assert page.get_by_role('region',name='В работе').get_by_role('button',name='Смета').count()==1
            page.screenshot(path=OUT/f'transfer-{variant}.png')
            record({'kind':'drag','source':41,'destination':42},{'kind':'dropped','source':41,'destination':42})
            hold = page.get_by_role('button',name='Передать управление')
            page.mouse.move(*center(hold))
            page.mouse.down()
            page.keyboard.press('Space')
            page.mouse.up()
            assert page.get_by_role('status').inner_text()=='На паузе'
            record({'kind':'handoff','control':51},{'kind':'paused'})
            assert not errors, errors
            print('Layout',variant,'moved button, isolated scroll, two fields, drop, handoff')
        finally:
            page.close()
    OUTPUT.write_text(json.dumps(samples,indent=2)+'\n')
    return samples


if __name__=='__main__':
    with sync_playwright() as pw:
        browser=pw.chromium.launch(headless=True,executable_path=os.getenv('MIKA_BROWSER') or shutil.which('chromium'))
        try:
            rows=run(browser)
        finally:
            browser.close()
    if os.getenv('MIKA_TRANSFER_CHECKER'):
        verify(os.environ['MIKA_TRANSFER_CHECKER'],rows)
