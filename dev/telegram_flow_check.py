"""Chromium and the development bridge only. No Telegram client or live contacts."""
from figure_check import main, OUTPUT

INTRO = "Привет, я Мика и меня сильно прокачали"
ORIGINAL = f"В Telegram полистай чаты без поиска, найди Алексея Новикова и отправь ему голосовое «{INTRO}»"


def check(browser, url):
    for template, case, width, height, lang in [
        ("voice", "draft", 1410, 900, "ru"), ("deliver", "unknown", 1040, 730, "en"),
        ("deliver", "unbound", 760, 620, "ru"), ("contact", "choose", 600, 480, "en"),
        ("deliver", "sent", 1410, 900, "ru"), ("voice", "slow", 760, 620, "en"),
        ("voice", "draft", 600, 480, "en"), ("contact", "verified", 1040, 730, "ru"),
    ]:
        p = browser.new_page(viewport={"width": width, "height": height}, reduced_motion="reduce")
        errors = []
        p.on("pageerror", lambda err: errors.append(str(err)))
        p.set_default_timeout(20000)

        def el(key):
            return p.locator(f"[data-{key}]").first

        def click(key):
            el(key).click()

        def actions():
            return p.evaluate("window.recordedTasks")

        def shot(label):
            for key in ["scroll", "telegram-command"]:
                assert el(key).evaluate("e=>e.scrollWidth<=e.clientWidth+2"), key
            for box in p.locator("[data-telegram-body],[data-telegram-owner]").all():
                assert box.evaluate("""e=>{
                  const s=getComputedStyle(e);
                  return parseFloat(s.paddingLeft)>=8 && s.color!==s.backgroundColor && s.resize==='vertical';
                }"""), "unreadable or unstyled instruction"
            p.screenshot(path=OUTPUT / f"telegram-{label}-{width}.png", animations="disabled")

        try:
            p.goto(f"{url}?mock=home&window&lang={lang}&runFixture=partial&telegramFixture={case}", timeout=90000)
            p.locator("[data-home] canvas[data-ready=yes]").first.wait_for(timeout=90000)
            p.evaluate("""()=>{
              const api=window.__TAURI_INTERNALS__, invoke=api.invoke.bind(api);
              window.recordedTasks=[];
              api.invoke=(cmd,args,...rest)=>{
                if(cmd==='flow_dictate' && args.action==='start' && window.cancelNextDictation){
                  window.cancelNextDictation=false;
                  return Promise.resolve(null);
                }
                if(cmd==='telegram_preview' && window.holdNextParse){
                  window.holdNextParse=false;
                  return new Promise(resolve=>{
                    window.finishOlderParse=()=>resolve(invoke(cmd,args,...rest));
                  });
                }
                if(cmd==='telegram_execute')window.recordedTasks.push(structuredClone(args));
                return invoke(cmd,args,...rest);
              };
              const Base=window.Audio;
              window.players=[];
              window.Audio=class extends Base{constructor(src){super(src);window.players.push(this)}};
            }""")
            click("nav=commands")
            click(f"scheme-template={template}")
            click("scheme-save")
            el('scheme-version="1"').wait_for()
            click("scheme-run")
            el("telegram-run").wait_for()
            assert not actions() and el("telegram-run").is_disabled()
            if template == "deliver":
                assert not el("telegram-contact").count()
                assert not el("telegram-intro").count()
                owner = el("telegram-owner")
                assert owner.input_value() == ""
                if case == "unknown":
                    owner.fill(ORIGINAL.replace("отправь", "не отправь"))
                    el("telegram-error=input").wait_for()
                    assert not actions() and el("telegram-run").is_disabled()
                    assert not el("telegram-preview").count()
                    owner.fill("")
                    click("telegram-mic")
                    p.wait_for_function("()=>document.querySelector('[data-telegram-owner]').value.length>0")
                    assert not actions()
                else:
                    owner.fill(ORIGINAL)
                    assert not actions()
                assert owner.input_value() == ORIGINAL
                el("telegram-preview").wait_for()
                assert "Алексея Новикова" in el("telegram-preview").inner_text()
                assert INTRO in el("telegram-preview").inner_text()
                assert not actions()
                spoken="В Телеграме без поиска найди Нину Орлову и отправь ей голосовое со словами Буду в семь."
                if case=="sent":
                    p.evaluate("()=>{window.cancelNextDictation=true}")
                    click("telegram-mic")
                    el("telegram-error=mic").wait_for()
                    assert el("telegram-run").is_disabled() and not actions()
                    assert owner.input_value()==ORIGINAL and not el("telegram-preview").count()
                    p.evaluate("()=>{window.holdNextParse=true}")
                    owner.fill(spoken)
                    p.wait_for_function("()=>!!window.finishOlderParse")
                    owner.fill(ORIGINAL)
                    el("telegram-preview").wait_for()
                    p.evaluate("()=>window.finishOlderParse()")
                    p.wait_for_timeout(350)
                    assert "Алексея Новикова" in el("telegram-preview").inner_text()
                    assert "Нину Орлову" not in el("telegram-preview").inner_text()
                owner.fill(spoken)
                assert el("telegram-run").is_disabled()
                p.wait_for_function("()=>document.querySelector('[data-telegram-preview]')?.innerText.includes('Нину Орлову')")
                assert "Буду в семь." in el("telegram-preview").inner_text()
                assert "Новикова" not in el("telegram-preview").inner_text()
                assert not actions()
                owner.fill(ORIGINAL)
                assert el("telegram-run").is_disabled()
                p.wait_for_function("()=>document.querySelector('[data-telegram-preview]')?.innerText.includes('Алексея Новикова')")
                shot("request")
            else:
                assert not el("telegram-owner").count()
                el("telegram-contact").fill("Алексей")
                assert el("telegram-run").is_disabled()
                el("telegram-contact").fill("Алексей Новиков")
                if template == "voice":
                    assert el("telegram-run").is_disabled()
                    click("telegram-intro")
                    assert el("telegram-body").input_value() == INTRO
                assert not actions()
                shot("prepare" if template == "voice" else "find")
            click("telegram-run")
            if case == "slow":
                click("telegram-stop")
                el("telegram-error=stopped").wait_for()
                p.wait_for_timeout(1650)
                assert not el("telegram-result").count()
            else:
                el(f"telegram-result={case}").wait_for()
                if case in ("draft", "unbound"):
                    note = el("telegram-recording").locator(".note")
                    note.wait_for()
                    assert INTRO in note.inner_text()
                    assert "Алексей Новиков" in note.inner_text()
                    assert note.evaluate("e=>e.scrollWidth<=e.clientWidth+1")
                    note.locator("button.play").click()
                    p.wait_for_function("()=>window.players.some(a=>a.currentTime>0.1)")
                    if case == "draft" and lang == "ru":
                        note.get_by_role("button", name="Изменить текст").click()
                        note.get_by_role("textbox").fill(INTRO + "!")
                        note.get_by_role("button", name="Перезаписать").click()
                        note.get_by_text(INTRO + "!", exact=True).wait_for()
                        note.locator("button.play").click()
                        p.wait_for_function("()=>window.players.some(a=>!a.paused)")
                else:
                    assert not el("telegram-recording").count()
                shot(case)
            assert not el("telegram-run").count()
            submitted = actions()
            assert len(submitted) == 1, submitted
            assert submitted[-1]["input"]["kind"] == {"contact": "find", "voice": "draft", "deliver": "instruction"}[template]
            if template == "deliver":
                assert submitted[-1]["input"] == {"kind": "instruction", "original": ORIGINAL}
            assert p.evaluate("""args=>window.__TAURI_INTERNALS__.invoke('telegram_execute',args)
                              .then(()=>false,()=>true)""", submitted[-1])
            saved = p.evaluate("""()=>window.__TAURI_INTERNALS__.invoke('flow_library',{
                  request:{action:'read',version:{id:1,revision:1}}})""")
            assert "Новиков" not in str(saved) and INTRO not in str(saved)
            if case in ("draft", "unbound"):
                p.evaluate("()=>window.dispatchEvent(new CustomEvent('mika-job-test',{detail:'call'}))")
                el("telegram-command").wait_for(state="detached")
                p.wait_for_function("()=>window.players.every(a=>a.paused)")
                click("nav=chat")
                assert not p.locator(".note").count()
                assert not p.evaluate("()=>window.__TAURI_INTERNALS__.invoke('voice_note_preview',{})")
                assert "Новиков" not in p.locator("body").inner_text()
            assert not errors, errors
            print("Telegram fixture", template, case, width, lang, "passed")
        except Exception:
            print("Errors", errors[:3], p.locator("body").inner_text()[-460:])
            p.screenshot(path=OUTPUT / f"telegram-problem-{width}.png", animations="disabled")
            raise
        finally:
            p.close()


if __name__ == "__main__":
    main(check)
