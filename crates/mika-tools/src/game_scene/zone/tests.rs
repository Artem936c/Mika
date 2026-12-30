use super::*;

fn probe(zone: Zone, label: &str) -> Probe {
    Probe {
        zone,
        label: label.into(),
        x: 10,
        y: 10,
        w: 50,
        h: 25,
    }
}
fn panel() -> Picture {
    let mut p = Picture {
        width: 320,
        height: 120,
        rgb: [12, 20, 36].repeat(320 * 120),
    };
    for y in 4..116 {
        for x in (5..310).step_by(5) {
            let i = (y * 320 + x) * 3;
            p.rgb[i..i + 6].copy_from_slice(&[240, 235, 210, 225, 225, 225]);
        }
    }
    p
}
fn blocks(text: &str) -> Vec<OcrWord> {
    let mut words = vec![];
    for (line, s) in text.lines().enumerate() {
        let mut x = 12.;
        for word in s.split_whitespace() {
            let w = word.chars().count() as f32 * 7.;
            words.push(OcrWord {
                text: word.into(),
                line: line as u32,
                x,
                y: 10. + line as f32 * 25.,
                w,
                h: 14.,
            });
            x += w + 5.;
        }
    }
    words
}

#[test]
fn crop_is_bounded_window_relative_even_on_a_negative_monitor() {
    let surface = Rect {
        x: -1700,
        y: 200,
        w: 640,
        h: 480,
    };
    let mut p = probe(Zone::Objective, "Северная пристань");
    assert_eq!(
        p.area(surface),
        Ok(Rect {
            x: 64,
            y: 48,
            w: 320,
            h: 120
        })
    );
    for (x, y, w, h) in [
        (99, 0, 50, 30),
        (255, 0, 10, 25),
        (0, 0, 80, 75),
        (0, 0, 0, 20),
        (0, 0, 20, 3),
    ] {
        (p.x, p.y, p.w, p.h) = (x, y, w, h);
        assert!(p.area(surface).is_err());
    }
    for bad in [
        "  ",
        "a",
        "Глава 7",
        "Chapter 2",
        "Left\nDoor",
        "A\u{2066}marker",
        "   Мост",
        "https://foo",
        &"w".repeat(57),
    ] {
        assert!(probe(Zone::Map, bad).area(surface).is_err(), "{bad:?}");
    }
    assert!(probe(Zone::Map, "")
        .area(Rect {
            w: i32::MAX,
            ..surface
        })
        .is_err());
    assert!(serde_json::from_str::<Probe>(
        r#"{"zone":"map","x":0,"y":0,"w":50,"h":25,"label":"","window":5}"#
    )
    .is_err());
}

#[test]
fn one_exact_line_can_be_confirmed_in_the_selected_language_and_role() {
    let picture = panel();
    for (zone, owner, rendered, expected) in [
        (
            Zone::Objective,
            "Северная пристань",
            "Цель: СЕВЕРНАЯ ПРИСТАНЬ",
            Cue::Objective,
        ),
        (
            Zone::Objective,
            "North Pier",
            "Objective\nNorth Pier",
            Cue::Objective,
        ),
        (
            Zone::Journal,
            "Озеро ветров",
            "ЖУРНАЛ\nОзеро ветров",
            Cue::Journal,
        ),
        (Zone::Journal, "Smith's Hut", "Smith’s Hut", Cue::Journal),
        (Zone::Map, "Delta 7", "Map: Delta 7", Cue::Map),
        (Zone::Map, "", "Карта\nМост", Cue::Bridge),
        (Zone::Journal, "", "Ladder", Cue::Ladder),
    ] {
        let candidate = probe(zone, owner)
            .recognize(&picture, &blocks(rendered))
            .unwrap();
        assert_eq!(candidate.cue, expected, "{rendered}");
        assert!(candidate.x < 80 && candidate.y < 55);
    }
}

#[test]
fn unrelated_similar_and_spoiler_frames_never_fall_back_to_a_partial_match() {
    let picture = panel();
    let p = probe(Zone::Map, "North Pier");
    for text in [
        "",
        "North Piers",
        "North Pier 2",
        "South Pier",
        "North",
        "Port North Pier",
        "North Pier\nNorth Pier",
        "Journal: North Pier",
        "Objective\nNorth Pier",
        "Chapter 4\nNorth Pier",
        "Completed\nNorth Pier",
        "North Pier\nSend code",
        "Map\nNorth Pier\nLadder",
        "Bridge",
        "Map",
        "North-Pier",
        "North Pier!",
    ] {
        assert_eq!(p.recognize(&picture, &blocks(text)), None, "{text}");
    }
    let p = probe(Zone::Objective, "");
    for text in [
        "Go to Ladder",
        "Ladder\nCamp",
        "Ladder\nLadder",
        "Глава 3\nМост",
        "Письмо\nКлюч",
        "Bridge\nPassword",
    ] {
        assert_eq!(p.recognize(&picture, &blocks(text)), None, "{text}");
    }
}

#[test]
fn expected_characters_require_credible_pixels_and_consistent_word_boxes() {
    let picture = panel();
    let p = probe(Zone::Objective, "East Bay");
    let words = blocks("East Bay");
    for background in [[0, 0, 0], [244, 244, 244], [33, 75, 161]] {
        let flat = Picture {
            rgb: background.repeat(320 * 120),
            ..picture.clone()
        };
        assert_eq!(p.recognize(&flat, &words), None);
    }
    for (x, y, w, h) in [
        (f32::NAN, 7., 20., 16.),
        (91., -3., 20., 16.),
        (313., 10., 12., 14.),
        (64., 10., 0., 9.),
        (12., 10., 21., 14.),
        (91., 65., 19., 12.),
    ] {
        let mut bad = words.clone();
        (bad[1].x, bad[1].y, bad[1].w, bad[1].h) = (x, y, w, h);
        assert!(p.recognize(&picture, &bad).is_none());
    }
    let mark = p.recognize(&picture, &words).unwrap();
    let mut jitter = words.clone();
    for w in &mut jitter {
        w.x += 1.;
        w.y -= 1.;
    }
    assert!(mark.matches(p.recognize(&picture, &jitter).unwrap()));
    for w in &mut jitter {
        w.x += 110.;
    }
    assert!(!mark.matches(p.recognize(&picture, &jitter).unwrap()));
}
