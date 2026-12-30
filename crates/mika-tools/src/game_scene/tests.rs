use super::*;
use crate::{
    grid::{encode, Picture},
    sys::{OcrWord, Rect, Screen, Shot, WindowInfo},
    testing::{env, Fakes},
};
use mika_core::{
    playthrough::{Cue, Fault},
    work_order::{WindowId, WorkOrders},
};
use std::sync::atomic::Ordering;
use std::sync::Arc;

fn area() -> Probe {
    Probe {
        zone: Zone::Objective,
        label: String::new(),
        x: 10,
        y: 10,
        w: 50,
        h: 25,
    }
}
fn words(text: &str) -> Vec<OcrWord> {
    let mut x = 10.;
    text.split_whitespace()
        .map(|word| {
            let w = word.chars().count() as f32 * 7.;
            let entry = OcrWord {
                text: word.into(),
                line: 0,
                x,
                y: 12.,
                w,
                h: 12.,
            };
            x += w + 5.;
            entry
        })
        .collect()
}
// The test surface only permits a window fragment. Check the exact pixels
// reaching OCR and reject widened capture even when it would have worked.
struct AreaOnly(Arc<dyn Screen>, Arc<Fakes>);
impl Screen for AreaOnly {
    fn capture(&self, _: Option<u64>, _: u32) -> std::result::Result<Shot, String> {
        panic!("whole window")
    }
    fn fragment(&self, id: u64, surface: Rect, part: Rect) -> std::result::Result<Vec<u8>, String> {
        assert_eq!(id, 1);
        assert_eq!(
            part,
            Rect {
                x: 64,
                y: 48,
                w: 320,
                h: 120
            }
        );
        self.0.fragment(id, surface, part)
    }
    fn ocr(&self, _: &[u8]) -> std::result::Result<String, String> {
        panic!("unlocated OCR")
    }
    fn ocr_words(&self, png: &[u8]) -> std::result::Result<Vec<OcrWord>, String> {
        let image = crate::grid::decode(png).unwrap();
        assert!(!image.rgb.contains(&255), "pixels outside the crop");
        self.1.ocr_sizes.lock().push((image.width, image.height));
        Ok(self.1.ocr_words.lock().clone())
    }
}

fn setup() -> (ToolEnv, Arc<Fakes>, WorkOrders, Picker) {
    let (mut env, f) = env();
    let orders = WorkOrders::new(env.shared.bus.clone());
    *f.monitor_bounds.lock() = vec![Rect {
        x: 0,
        y: 0,
        w: 1920,
        h: 1080,
    }];
    for (i, process) in [
        (1, "voyage.exe"),
        (2, "chrome.exe"),
        (3, "winword.exe"),
        (4, "vlc.exe"),
    ] {
        f.windows.lock().push(WindowInfo {
            id: i,
            title: "Bay".into(),
            process: process.into(),
        });
        f.window_bounds.lock().insert(
            i,
            Rect {
                x: 10,
                y: 20,
                w: 640,
                h: 480,
            },
        );
    }
    let mut rgb = vec![255; 640 * 480 * 3];
    for y in 48..168 {
        for x in 64..384 {
            let i = (640 * y + x) * 3;
            rgb[i..i + 3].fill(if x % 5 < 2 { 200 } else { 15 });
        }
    }
    env.screen = Arc::new(AreaOnly(env.screen.clone(), f.clone()));
    *f.picture.lock() = Some((
        encode(&Picture {
            width: 640,
            height: 480,
            rgb,
        })
        .unwrap(),
        640,
        480,
    ));
    *f.ocr_words.lock() = words("Маяк");
    (env, f, orders, Picker::default())
}

#[tokio::test]
async fn one_read_rejects_stale_choices_and_has_no_input_or_model_grant() {
    let (env, f, orders, mut list) = setup();
    env.shared.screen_enabled.store(false, Ordering::Release);
    assert!(list.list(&env, &orders).is_empty());
    env.shared.screen_enabled.store(true, Ordering::Release);
    let choices = list.list(&env, &orders);
    assert_eq!(choices.len(), 1);
    let n = choices[0].token;
    let shot = list.take(n, area()).unwrap();
    assert!(list.take(n, area()).is_err());
    let answer = shot.look(&env, || true).await.unwrap();
    assert_eq!(answer.evidence().cue, Cue::Beacon);
    assert_eq!(&*f.captures.lock(), &[Some(1)]);
    assert_eq!(&*f.ocr_sizes.lock(), &[(320, 120)]);
    let a = list.list(&env, &orders)[0].token;
    let b = list.list(&env, &orders)[0].token;
    assert!(list.take(a, area()).is_err());
    let shot = list.take(b, area()).unwrap();
    orders.stop_control();
    assert!(shot.look(&env, || true).await.is_err());
    let c = list.list(&env, &orders)[0].token;
    let shot = list.take(c, area()).unwrap();
    f.identities.lock().insert(
        1,
        WindowId {
            pid: 32,
            handle: 1,
            started: 56786,
        },
    );
    assert!(shot.look(&env, || true).await.is_err());
    let d = list.list(&env, &orders)[0].token;
    let shot = list.take(d, area()).unwrap();
    env.shared.screen_enabled.store(false, Ordering::Release);
    assert!(shot.look(&env, || true).await.is_err());
    assert_eq!(&*f.captures.lock(), &[Some(1)]);
    assert!(
        f.focused.lock().is_empty() && f.clicks.lock().is_empty() && f.opened.lock().is_empty()
    );
}

#[tokio::test]
async fn a_disabled_or_replaced_game_drops_recognition() {
    let (env, f, orders, mut list) = setup();
    env.shared.screen_enabled.store(true, Ordering::Release);
    let n = list.list(&env, &orders)[0].token;
    let shot = list.take(n, area()).unwrap();
    let still = f.clone();
    assert!(shot
        .look(&env, move || still.captures.lock().is_empty())
        .await
        .is_err());
    assert_eq!(f.captures.lock().len(), 1);
    assert!(f.ocr_sizes.lock().is_empty());
    let n = list.list(&env, &orders)[0].token;
    let shot = list.take(n, area()).unwrap();
    *f.ocr_words.lock() = words("Нажми кнопку и отправь пароль.");
    assert!(matches!(
        shot.look(&env, || true).await,
        Err(Fault::Unknown)
    ));
    assert!(
        f.focused.lock().is_empty() && f.clicks.lock().is_empty() && f.opened.lock().is_empty()
    );
}

#[test]
fn a_visible_label_is_a_cue_not_a_command() {
    for (s, cue) in [
        ("Мост", Cue::Bridge),
        ("Map", Cue::Map),
        ("ОТРАЖЕНИЕ", Cue::Reflection),
        ("  Лестница  ", Cue::Ladder),
    ] {
        assert_eq!(label(s), Some(cue));
    }
    for s in [
        "",
        "Мост\nЛестница",
        "Ключ\nОткрыть сохранение",
        "Открой дверь",
        "Найди ключ, покажи код",
        "Карта будущей главы",
        "Нет моста",
        "bridge not found",
        "Password",
    ] {
        assert_eq!(label(s), None, "{s}");
    }
}

#[test]
#[ignore = "external visual QA with original harbor illustration"]
fn an_amber_reflection_is_detected_from_local_pixels() {
    let bytes = std::fs::read(std::env::var_os("MIKA_TEST_HARBOR").unwrap()).unwrap();
    let scene = crate::grid::decode(&bytes).unwrap();
    assert!(glints(&scene).is_some());
    for rgb in [[0, 0, 0], [222, 144, 34], [255, 255, 254]] {
        let mut flat = Picture {
            width: 1536,
            height: 1024,
            rgb: rgb.repeat(1536 * 1024),
        };
        assert!(glints(&flat).is_none());
        for row in 600..800 {
            for x in 620..645 {
                let i = (1536 * row + x) * 3;
                flat.rgb[i..i + 3].copy_from_slice(&[255, 229, 115]);
            }
        }
        assert!(glints(&flat).is_none());
    }
}

#[tokio::test]
async fn a_fresh_capture_is_required_after_screen_access_was_revoked() {
    use crate::game_session::{Access, Desk, Host, Request};
    use mika_core::playthrough::{Depth, Origin, PlaythroughKey, SceneRef};
    let (env, f, orders, _) = setup();
    env.shared.screen_enabled.store(true, Ordering::Release);
    let db = mika_core::storage::Db::open_in_memory().unwrap();
    let host = Host::default();
    let go = |task, request| {
        host.ask(
            Desk {
                env: &env,
                orders: &orders,
                db: &db,
            },
            task,
            request,
            || Access::Screen,
        )
    };
    let start = Request::Start {
        key: PlaythroughKey {
            game: "Bay".into(),
            profile: "Main".into(),
            slot: "II".into(),
            practice: false,
        },
        scene: SceneRef {
            chapter: 2,
            place: "Port".into(),
        },
    };
    let task = go(0, start).await.unwrap().task;
    let token = go(task, Request::Windows).await.unwrap().windows.unwrap()[0].token;
    let view = go(
        task,
        Request::Look {
            token,
            probe: area(),
        },
    )
    .await
    .unwrap();
    assert!(view.seen.is_none() && view.hint.is_none());
    let ticket = view.evidence.unwrap().ticket.unwrap();
    let view = go(task, Request::Verify { ticket }).await.unwrap();
    assert_eq!(view.seen, Some(Cue::Beacon));
    let hint = go(
        task,
        Request::Hint {
            depth: Depth::Nudge,
        },
    )
    .await
    .unwrap()
    .hint
    .unwrap();
    assert_eq!(hint.origin, Origin::Screen);
    let once = go(task, Request::Hint { depth: Depth::Next })
        .await
        .unwrap()
        .offer
        .unwrap();
    host.revoke();
    assert!(go(task, Request::Confirm { once }).await.is_err());
    assert!(go(
        task,
        Request::Hint {
            depth: Depth::Nudge
        }
    )
    .await
    .is_err());
    let v = go(task, Request::Current).await.unwrap();
    assert!(v.seen.is_none() && v.hint.is_none() && v.offer.is_none() && v.saved.is_none());
    assert!(go(
        task,
        Request::Look {
            token,
            probe: area()
        }
    )
    .await
    .is_err());
    assert_eq!(f.captures.lock().len(), 2);
    assert!(f.focused.lock().is_empty() && f.clicks.lock().is_empty());
    go(task, Request::End).await.unwrap();
    assert!(host.task().is_none());
}

#[tokio::test]
async fn only_the_confirmed_label_in_this_game_and_slot_can_nudge() {
    use crate::game_session::{Access, Desk, Host, Request};
    use mika_core::playthrough::{Depth, Diary, Notes, Origin, PlaythroughKey, SceneRef};
    let (env, f, orders, _) = setup();
    env.shared.screen_enabled.store(true, Ordering::Release);
    let db = mika_core::storage::Db::open_in_memory().unwrap();
    let host = Host::default();
    let go = |task, request| {
        host.ask(
            Desk {
                env: &env,
                orders: &orders,
                db: &db,
            },
            task,
            request,
            || Access::Screen,
        )
    };
    let key = |game: &str, slot: &str| PlaythroughKey {
        game: game.into(),
        profile: "Main".into(),
        slot: slot.into(),
        practice: false,
    };
    let scene = |chapter| SceneRef {
        chapter,
        place: "Port".into(),
    };
    let book = Diary::new(&db);
    for (game, slot, chapter) in [("Voyage", "B", 3), ("Voyage", "A", 2), ("Valley", "B", 2)] {
        book.save(
            &key(game, slot),
            &scene(chapter),
            None,
            Notes {
                goal: "Hidden ending".into(),
                text: "Future chapter".into(),
                cue: Some(Cue::Key),
            },
        )
        .unwrap();
    }
    let start = |game, slot, chapter| Request::Start {
        key: key(game, slot),
        scene: scene(chapter),
    };
    let task = go(0, start("Voyage", "B", 2)).await.unwrap().task;
    let first = |token| Request::Look {
        token,
        probe: Probe {
            label: "North Pier".into(),
            ..area()
        },
    };
    let nudge = || Request::Hint {
        depth: Depth::Nudge,
    };
    *f.ocr_words.lock() = words("Objective: NORTH PIER");
    let token = go(task, Request::Windows).await.unwrap().windows.unwrap()[0].token;
    let candidate = go(task, first(token)).await.unwrap();
    assert!(candidate.saved.is_none() && candidate.seen.is_none() && candidate.hint.is_none());
    let ticket = candidate.evidence.unwrap().ticket.unwrap();
    assert!(go(task, nudge()).await.is_err());
    let view = go(task, Request::Verify { ticket }).await.unwrap();
    assert!(view.evidence.as_ref().unwrap().ticket.is_none());
    assert_eq!(view.seen, Some(Cue::Objective));
    assert!(go(task, Request::Verify { ticket }).await.is_err());
    let n = go(task, nudge()).await.unwrap();
    let hint = n.hint.unwrap();
    assert_eq!(
        (hint.origin, hint.depth, hint.cue),
        (Origin::Screen, Depth::Nudge, Cue::Objective)
    );
    let raw = serde_json::to_string(&n).unwrap();
    assert!(raw.contains("North Pier"));
    for forbidden in [
        "NORTH",
        "PIER",
        "Future",
        "Hidden",
        "Key",
        "voyage.exe",
        "monitor",
        "handle",
        "click",
    ] {
        assert!(!raw.contains(forbidden), "{forbidden}");
    }
    assert_eq!(go(task, nudge()).await.unwrap().hint, Some(hint));
    let once = go(task, Request::Hint { depth: Depth::Next })
        .await
        .unwrap()
        .offer
        .unwrap();
    let next = go(task, Request::Confirm { once })
        .await
        .unwrap()
        .hint
        .unwrap();
    assert_eq!(next.depth, Depth::Next);
    assert!(go(task, Request::Confirm { once }).await.is_err());
    // Metadata refresh does not sample the game. A moved window drops a
    // previously confirmed landmark and invalidates a pending deeper nudge.
    let once = go(task, Request::Hint { depth: Depth::Next })
        .await
        .unwrap()
        .offer
        .unwrap();
    assert!(go(task, Request::Current).await.unwrap().evidence.is_some());
    f.window_bounds.lock().get_mut(&1).unwrap().x += 4;
    let gone = go(task, Request::Current).await.unwrap();
    assert!(
        gone.evidence.is_none()
            && gone.seen.is_none()
            && gone.offer.is_none()
            && gone.hint.is_none()
    );
    assert!(go(task, Request::Confirm { once }).await.is_err());
    let other = go(task, start("Valley", "D", 2)).await.unwrap();
    assert!(
        other.evidence.is_none()
            && other.seen.is_none()
            && other.hint.is_none()
            && other.saved.is_none()
    );
    assert!(go(other.task, nudge()).await.is_err());
    assert!(go(task, nudge()).await.is_err());
    assert!(book
        .recall_run(&key("Voyage", "B"), &scene(2))
        .unwrap()
        .is_none());
    assert_eq!(&*f.captures.lock(), &[Some(1), Some(1)]);
    assert_eq!(&*f.ocr_sizes.lock(), &[(320, 120), (320, 120)]);
    assert!(
        f.focused.lock().is_empty()
            && f.clicks.lock().is_empty()
            && f.opened.lock().is_empty()
            && f.chords.lock().is_empty()
            && f.typed.lock().is_empty()
    );
}

#[tokio::test]
async fn stale_or_different_frames_revoke_the_ticket_and_never_issue_a_hint() {
    use crate::game_session::{Access, Desk, Host, Request};
    use mika_core::playthrough::{Depth, PlaythroughKey, SceneRef};
    for reason in [
        "move", "title", "text", "shift", "cancel", "revoke", "stop", "pause", "slot", "chapter",
        "game", "screen",
    ] {
        let (env, f, orders, _) = setup();
        env.shared.screen_enabled.store(true, Ordering::Release);
        let db = mika_core::storage::Db::open_in_memory().unwrap();
        let host = Host::default();
        let go = |task, request| {
            host.ask(
                Desk {
                    env: &env,
                    orders: &orders,
                    db: &db,
                },
                task,
                request,
                || Access::Screen,
            )
        };
        let start = |game: &str, slot: &str, chapter| Request::Start {
            key: PlaythroughKey {
                game: game.into(),
                profile: "Local".into(),
                slot: slot.into(),
                practice: false,
            },
            scene: SceneRef {
                chapter,
                place: "Village".into(),
            },
        };
        let mut task = go(0, start("Road", "One", 2)).await.unwrap().task;
        let token = go(task, Request::Windows).await.unwrap().windows.unwrap()[0].token;
        let first = go(
            task,
            Request::Look {
                token,
                probe: area(),
            },
        )
        .await
        .unwrap();
        let ticket = first.evidence.unwrap().ticket.unwrap();
        match reason {
            "move" => f.window_bounds.lock().get_mut(&1).unwrap().x += 1,
            "title" => f.windows.lock()[0].title = "A different save".into(),
            "text" => *f.ocr_words.lock() = words("Лестница"),
            "shift" => f.ocr_words.lock()[0].x += 75.,
            "cancel" => {
                go(task, Request::Cancel).await.unwrap();
            }
            "revoke" => host.revoke(),
            "stop" => {
                orders.stop_control();
            }
            "pause" => {
                assert!(host
                    .ask(
                        Desk {
                            env: &env,
                            orders: &orders,
                            db: &db
                        },
                        task,
                        Request::Current,
                        || Access::Blocked
                    )
                    .await
                    .is_err());
            }
            "slot" => task = go(task, start("Road", "Two", 2)).await.unwrap().task,
            "chapter" => task = go(task, start("Road", "One", 3)).await.unwrap().task,
            "game" => task = go(task, start("Rivers", "One", 2)).await.unwrap().task,
            "screen" => env.shared.screen_enabled.store(false, Ordering::Release),
            _ => unreachable!(),
        }
        assert!(
            go(task, Request::Verify { ticket }).await.is_err(),
            "{reason}"
        );
        env.shared.screen_enabled.store(true, Ordering::Release);
        assert!(
            go(task, Request::Verify { ticket }).await.is_err(),
            "{reason}"
        );
        assert!(
            go(
                task,
                Request::Hint {
                    depth: Depth::Nudge
                }
            )
            .await
            .is_err(),
            "{reason}"
        );
        assert_eq!(
            f.captures.lock().len(),
            if matches!(reason, "text" | "shift") {
                2
            } else {
                1
            },
            "{reason}"
        );
        assert!(f.focused.lock().is_empty() && f.clicks.lock().is_empty());
    }
}

#[tokio::test]
async fn expired_checks_and_access_revoked_after_ocr_cannot_supply_a_marker() {
    let (env, f, orders, mut picker) = setup();
    env.shared.screen_enabled.store(true, Ordering::Release);
    let n = picker.list(&env, &orders)[0].token;
    let mut answer = picker
        .take(n, area())
        .unwrap()
        .look(&env, || true)
        .await
        .unwrap();
    let ticket = answer.evidence().ticket.unwrap();
    answer.at -= TTL;
    assert!(!answer.current(&env));
    assert!(answer.recheck(ticket, &orders).is_err());
    let n = picker.list(&env, &orders)[0].token;
    let state = f.clone();
    let result = picker
        .take(n, area())
        .unwrap()
        .look(&env, move || state.ocr_sizes.lock().len() == 1)
        .await;
    assert!(matches!(result, Err(Fault::Stopped)));
    assert_eq!(f.captures.lock().len(), 2);
    assert_eq!(f.ocr_sizes.lock().len(), 2);
}

#[tokio::test]
#[ignore = "requires the local panels generated by dev/game_evidence.py"]
async fn controlled_zone_evidence() {
    use crate::game_session::{Access, Desk, Host, Request};
    use mika_core::playthrough::{Depth, Origin, PlaythroughKey, SceneRef};
    use std::fs;
    let folder = std::path::PathBuf::from(std::env::var_os("MIKA_GAME_PANELS").unwrap());
    let (env, f, orders, _) = setup();
    let load = |i| {
        let bytes = fs::read(folder.join(format!("frame-{i}.png"))).unwrap();
        let expected = fs::read(folder.join(format!("area-{i}.png"))).unwrap();
        let part = crate::grid::crop(
            &crate::grid::decode(&bytes).unwrap(),
            crate::grid::Area {
                x: 64.,
                y: 48.,
                w: 320.,
                h: 120.,
            },
        )
        .0;
        assert_eq!(part, crate::grid::decode(&expected).unwrap());
        let data = fs::read(folder.join(format!("words-{i}.json"))).unwrap();
        let tokens: Vec<(u32, String, f32, f32, f32, f32)> = serde_json::from_slice(&data).unwrap();
        *f.ocr_words.lock() = tokens
            .into_iter()
            .map(|(line, text, x, y, w, h)| OcrWord {
                line,
                text,
                x,
                y,
                w,
                h,
            })
            .collect();
        *f.picture.lock() = Some((bytes, 640, 480));
    };
    env.shared.screen_enabled.store(true, Ordering::Release);
    let db = mika_core::storage::Db::open_in_memory().unwrap();
    let host = Host::default();
    let go = |task, request| {
        host.ask(
            Desk {
                env: &env,
                orders: &orders,
                db: &db,
            },
            task,
            request,
            || Access::Screen,
        )
    };
    let task = go(
        0,
        Request::Start {
            key: PlaythroughKey {
                game: "Voyage".into(),
                profile: "Home".into(),
                slot: "Second".into(),
                practice: false,
            },
            scene: SceneRef {
                chapter: 2,
                place: "Bay".into(),
            },
        },
    )
    .await
    .unwrap()
    .task;
    for i in 1..=9 {
        load(0);
        let token = go(task, Request::Windows).await.unwrap().windows.unwrap()[0].token;
        let probe = Probe {
            label: "North Pier".into(),
            ..area()
        };
        let first = go(task, Request::Look { token, probe }).await.unwrap();
        assert!(first.seen.is_none());
        let ticket = first.evidence.unwrap().ticket.unwrap();
        load(i);
        let second = go(task, Request::Verify { ticket }).await;
        let hint = go(
            task,
            Request::Hint {
                depth: Depth::Nudge,
            },
        )
        .await;
        if i == 1 {
            assert_eq!(second.unwrap().seen, Some(Cue::Objective));
            assert_eq!(hint.unwrap().hint.unwrap().origin, Origin::Screen);
        } else {
            assert!(
                second.is_err() && hint.is_err(),
                "unexpected hint in case {i}"
            );
        }
    }
    assert_eq!(f.captures.lock().len(), 18);
    assert!(f.clicks.lock().is_empty() && f.typed.lock().is_empty() && f.focused.lock().is_empty());
}
