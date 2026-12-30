"""Read-only grid, point and numbered controls on the actual Svelte surface."""
from figure_check import OUTPUT, main


def check(browser, url):
    for lang, mode, path, count in [
        ("ru", "grid", "", 9), ("en", "grid", "7", 9), ("ru", "grid", "731", 9),
        ("ru", "point", "7", 1), ("en", "arrow", "", 1), ("ru", "numbers", "", 4),
        ("ru", "scroll", "", 2), ("en", "scroll", "", 2)
    ]:
        page = browser.new_page(viewport={"width": 1280, "height": 720}, device_scale_factor=1.5)
        errors = []
        page.on("pageerror", lambda e: errors.append(str(e)))
        page.set_default_timeout(6000)
        try:
            page.goto(f"{url}?view=target&mock=grid&grid=1&mode={mode}&path={path}&lang={lang}")
            ui = page.locator('[data-guide="painted"]')
            ui.wait_for(timeout=90000)
            assert ui.locator("[data-cell]").count() == count
            assert ui.evaluate("e => getComputedStyle(e).pointerEvents") == "none"
            assert page.get_by_text("Экран 2" if lang == "ru" else "Display 2", exact=True).count() == 1
            if mode == "point":
                r = ui.locator("[data-cell]").bounding_box()
                assert abs(r['x'] + r['width']/2 - (1920 - 1387)/1.5) < 1
                assert abs(r['y'] + r['height']/2 - 780/1.5) < 1
            if mode == "grid" and path == "731":
                assert ui.locator(".lens").is_visible()
            page.add_style_tag(content="body{background:linear-gradient(125deg,#282847 25%,#babdd2 76%,#fafaff)}")
            suffix = ""
            if mode == "scroll":
                suffix = "-" + lang
                assert ui.locator(".tag.scroll").count() == 2
                assert ui.locator(".badge").all_inner_texts() == ["1", "2"]
                hint = ui.locator(".ribbon").inner_text()
                assert ("Прокрути" in hint if lang == "ru" else "scroll area" in hint)
                assert "нажми" not in hint and "click" not in hint
                areas = ui.locator(".tag.scroll").evaluate_all(
                    "els=>els.map(e=>{const r=e.getBoundingClientRect();return [r.x,r.y,r.width,r.height]})"
                )
                assert areas == [[140, 100, 400, 480], [560, 100, 580, 480]], areas
                # A second test-only surface below the click-through overlay.
                page.evaluate("""ru=>{
                  const headings=ru?["В очереди","В работе"]:["Queue","In progress"];
                  const files=ru?["Заметки","Сводка","Презентация","Встреча","Проверка","Отчёт"]:
                                  ["Notes","Overview","Presentation","Meeting","Check","Report"];
                  document.body.style.background="#10131f";
                  const overlay=document.querySelector('[data-guide]');
                  for(const [i,label] of headings.entries()){
                    const host=document.createElement("section");
                    host.style.cssText='position:absolute;top:100px;height:480px;overflow-y:auto;background:#1c2031;border-radius:12px;color:#e5e9fd;font:16px system-ui;left:'+(i?560:140)+'px;width:'+(i?580:400)+'px';
                    const head=document.createElement("h2");
                    head.textContent=label;head.style.cssText="padding-left:80px;line-height:50px;margin:0;font-size:18px";
                    host.append(head);
                    for(let n=0;n<12;n++){
                      const row=document.createElement("div");
                      row.style.cssText="padding:18px 28px;border-top:1px solid #343751";
                      row.textContent=files[(n+2*i)%files.length]+"  ·  "+(n+1);
                      host.append(row)
                    }
                    overlay.before(host);
                  }
                }""", lang == "ru")
                # A numbered mark must be drawn above its list while still
                # letting a real click through. Verify both stacking and hit testing.
                assert page.evaluate("""()=>{
                    const badges=document.querySelectorAll('[data-guide] .tag.scroll .badge');
                    return [...badges].every(el=>{
                        const r=el.getBoundingClientRect(),x=r.x+5,y=r.y+12;
                        if(!document.elementFromPoint(x,y)?.closest('section'))return false;
                        el.style.pointerEvents="auto";
                        const top=el.contains(document.elementFromPoint(x,y));
                        el.style.removeProperty('pointer-events');
                        return top;
                    });
                }""")
            page.screenshot(path=OUTPUT / f"grid-{mode}{path}{suffix}.png", scale="css")
            page.emulate_media(forced_colors="active", reduced_motion="reduce")
            assert ui.locator("[data-cell]").first.is_visible()
            assert not errors, errors
            print(lang, mode, path, "passed")
        finally:
            page.close()


if __name__ == "__main__":
    main(check)
