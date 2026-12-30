use super::super::tests::order;
use super::*;
use crate::{
    presentation,
    workbook::tests::{sample, tamper},
};
use std::fs;
use tempfile::tempdir;

fn empty(dir: &Path) -> bool {
    fs::read_dir(dir).unwrap().next().is_none()
}

#[test]
fn all_four_or_none_when_a_write_fails_or_destination_changes() {
    let input = tempdir().unwrap();
    let selected = sample(input.path(), false);
    let mut desk = Desk::open(order(), selected).unwrap();
    desk.assess(0, "2026-03").unwrap();
    let result = desk.stage_bundle(vec![]).unwrap();
    let out = tempdir().unwrap();
    assert_eq!(result.documents.len(), 4);
    assert_eq!(result.kopecks, 29_740_000);
    assert!(result.deck.correction.is_none());
    let p = out.path();
    let id = result.ticket;
    assert!(desk
        .publish(id, p, false, |i, _| if i == 2 {
            Err(Error::Write)
        } else {
            Ok(())
        })
        .is_err());
    assert!(empty(p));
    assert!(desk
        .publish(id, p, false, |i, folder| {
            if i == 3 {
                fs::write(folder.join("Отчёт.docx"), b"empty").unwrap()
            }
            Ok(())
        })
        .is_err());
    assert!(empty(p));
    let reserved = p.join(&result.folder);
    fs::create_dir(&reserved).unwrap();
    fs::write(reserved.join("личное"), b"user").unwrap();
    assert!(desk.commit_bundle(id, p, false).is_err());
    assert_eq!(fs::read(reserved.join("личное")).unwrap(), b"user");
    let receipt = desk.commit_bundle(id, p, true).unwrap();
    assert_ne!(receipt.folder, result.folder);
    let published = p.join(&receipt.folder);
    assert_eq!(fs::read_dir(&published).unwrap().count(), 4);
    for kind in Format::ALL {
        assert!(published.join(kind.name()).exists())
    }
    let replay = desk.commit_bundle(id, p, true).unwrap();
    assert!(replay.reused);
    assert_eq!(receipt.folder, replay.folder);
    assert_eq!(fs::read_dir(p).unwrap().count(), 2);
    fs::write(published.join("Отчёт.docx"), b"modified after save").unwrap();
    assert!(desk.commit_bundle(id, p, false).is_err());
}
#[test]
fn isolated_cover_fix_preserves_author_and_rechecks_the_chosen_template() {
    let tmp = tempdir().unwrap();
    let mut desk = Desk::open(order(), sample(tmp.path(), false)).unwrap();
    desk.assess(0, "2026-03").unwrap();
    let (v, _) = desk.bundle_facts().unwrap();
    let notes = [
        "Пояснить динамику.".to_owned(),
        "Авторская заметка".to_owned(),
    ];
    let deck = presentation::build_slides(&v, &notes).unwrap();
    let before = tamper(&deck, "ppt/slides/slide1.xml", "297 400 ₽", "297 040 ₽");
    let path = tmp.path().join("Обложка.pptx");
    fs::write(&path, &before).unwrap();
    let result = desk.stage_bundle(vec![path.clone()]).unwrap();
    assert_eq!(result.deck.correction.as_ref().unwrap().from, "297 040 ₽");
    let out = tempdir().unwrap();
    assert!(desk
        .commit_bundle(result.ticket, out.path(), false)
        .is_err());
    let next = desk.correct_bundle(result.ticket).unwrap();
    assert_ne!(next.ticket, result.ticket);
    assert!(next.deck.correction.is_none());
    assert_eq!(next.deck.notes, notes);
    assert_eq!(fs::read(&path).unwrap(), before);
    fs::write(path, b"changed by author").unwrap();
    assert!(desk.commit_bundle(next.ticket, out.path(), false).is_err());
    assert!(empty(out.path()))
}
#[test]
fn scope_loss_after_the_last_write_does_not_publish() {
    let tmp = tempdir().unwrap();
    let mut desk = Desk::open(order(), sample(tmp.path(), false)).unwrap();
    desk.assess(0, "2026-03").unwrap();
    let result = desk.stage_bundle(vec![]).unwrap();
    let stop = desk.stop.clone();
    let out = tempdir().unwrap();
    assert!(desk
        .publish(result.ticket, out.path(), false, |i, _| {
            if i == 4 {
                stop.cancel()
            }
            Ok(())
        })
        .is_err());
    assert!(empty(out.path()))
}
#[test]
#[ignore = "use only input, replacement and a private temporary output directory"]
fn monthly_bundle_real_inputs() {
    let base = PathBuf::from(std::env::var_os("MIKA_TEST_EXAMPLES").unwrap());
    let good = tempdir().unwrap();
    let copy = tempdir().unwrap();
    let original = ["Образец", "Юг", "Центр", "Север"]
        .map(|n| base.join("01_Вход").join(format!("{n}.xlsx")))
        .to_vec();
    let mut d = Desk::open(order(), original.clone()).unwrap();
    assert!(d.assess(0, "2026-03").unwrap().totals.is_none());
    assert!(d.stage_bundle(vec![]).is_err());
    let fixed = copy.path().join("Центр.xlsx");
    let corrected = fs::read(base.join("02_Замена/Центр.xlsx")).unwrap();
    fs::write(&fixed, &corrected).unwrap();
    d.replace(2, fixed.clone()).unwrap();
    let preview = d.stage_bundle(vec![]).unwrap();
    assert_eq!((preview.kopecks, preview.delta), (29_740_000, 3_220_000));
    let first = d.commit_bundle(preview.ticket, good.path(), false).unwrap();
    let first_dir = good.path().join(&first.folder);
    let first_bytes = fs::read(first_dir.join("Отчёт.docx")).unwrap();
    let draft = d.stage_bundle(vec![]).unwrap();
    assert!(
        d.commit_bundle(draft.ticket, good.path(), false)
            .unwrap()
            .reused
    );
    let final_version = d.stage_bundle(vec![]).unwrap();
    let after = tamper(&corrected, "xl/worksheets/sheet1.xml", "96200", "97500");
    fs::write(&fixed, after).unwrap();
    assert!(d
        .commit_bundle(final_version.ticket, good.path(), true)
        .is_err());
    d.refresh().unwrap();
    d.replace(2, fixed).unwrap();
    let new = d.stage_bundle(vec![]).unwrap();
    assert_eq!((new.kopecks, new.delta), (29_870_000, 3_090_000));
    let second = d.commit_bundle(new.ticket, good.path(), true).unwrap();
    assert_ne!(first.folder, second.folder);
    assert_eq!(fs::read(first_dir.join("Отчёт.docx")).unwrap(), first_bytes);
    if let Some(result) = std::env::var_os("MIKA_BUNDLE_AUDIT") {
        let dest = PathBuf::from(result);
        fs::create_dir(&dest).unwrap();
        for receipt in [&first, &second] {
            fs::create_dir(dest.join(&receipt.folder)).unwrap();
            for kind in Format::ALL {
                let name = kind.name();
                fs::copy(
                    good.path().join(&receipt.folder).join(name),
                    dest.join(&receipt.folder).join(name),
                )
                .unwrap();
            }
        }
    }
}

#[test]
fn cleanup_never_removes_unrelated_entries_or_a_replaced_folder() {
    let tmp = tempdir().unwrap();
    let mut d = Desk::open(order(), sample(tmp.path(), false)).unwrap();
    d.assess(0, "2026-03").unwrap();
    let v = d.stage_bundle(vec![]).unwrap();
    for replace in [false, true] {
        let out = tempdir().unwrap();
        let preserved = out.path().join("different");
        assert!(d
            .publish(v.ticket, out.path(), false, |i, stage| {
                if i == 1 {
                    if replace {
                        fs::rename(stage, &preserved).unwrap();
                        fs::create_dir(stage).unwrap();
                    }
                    fs::write(stage.join("user.dat"), b"me").unwrap();
                    return Err(Error::Write);
                }
                Ok(())
            })
            .is_err());
        assert!(!out.path().join(&v.folder).exists());
        let temp = fs::read_dir(out.path())
            .unwrap()
            .filter_map(|entry| entry.ok())
            .map(|e| e.path())
            .find(|p| p.join("user.dat").exists())
            .expect("an unrelated entry must survive cleanup");
        assert_eq!(fs::read(temp.join("user.dat")).unwrap(), b"me");
        assert_eq!(fs::read_dir(temp).unwrap().count(), 1);
    }
}

#[test]
fn revoking_the_workbook_revokes_the_separate_template_selection() {
    let tmp = tempdir().unwrap();
    let mut d = Desk::open(order(), sample(tmp.path(), false)).unwrap();
    d.assess(0, "2026-03").unwrap();
    let (sales, _) = d.bundle_facts().unwrap();
    let path = tmp.path().join("Template.pptx");
    fs::write(
        &path,
        presentation::build_slides(&sales, &["Note 1".into(), "Note 2".into()]).unwrap(),
    )
    .unwrap();
    d.stage_bundle(vec![path]).unwrap();
    let extra = d
        .staged
        .as_ref()
        .unwrap()
        .templates
        .as_ref()
        .unwrap()
        .scope()
        .clone();
    assert!(extra.active());
    d.close();
    assert!(!extra.active());
}

#[test]
fn a_revised_visual_command_cannot_publish_any_file_or_claim_success() {
    let input = tempdir().unwrap();
    let mut desk = Desk::open(order(), sample(input.path(), false)).unwrap();
    desk.assess(0, "2026-03").unwrap();
    let b = desk.stage_bundle(vec![]).unwrap();
    let dest = tempdir().unwrap();
    let permit = std::cell::Cell::new(2);
    let attempt = desk.commit_bundle_while(b.ticket, dest.path(), false, || {
        let left = permit.get();
        permit.set(i32::saturating_sub(left, 1));
        left > 0
    });
    assert!(matches!(attempt, Err(Error::Stopped)));
    assert!(!desk.published());
    assert!(empty(dest.path()));
    desk.commit_bundle_while(b.ticket, dest.path(), false, || true)
        .unwrap();
    assert!(desk.published());
    let replay = desk.commit_bundle_while(b.ticket, dest.path(), false, || false);
    assert!(matches!(replay, Err(Error::Stopped)));
}

#[test]
fn opening_a_result_accepts_only_the_published_verified_file() {
    let tmp = tempdir().unwrap();
    let mut d = Desk::open(order(), sample(tmp.path(), false)).unwrap();
    d.assess(0, "2026-03").unwrap();
    let b = d.stage_bundle(vec![]).unwrap();
    let nope = |_: &Path| -> Result<()> { panic!("unexpected launch") };
    assert!(d.open_result(b.ticket, Format::Docx, nope).is_err());
    let r = d.commit_bundle(b.ticket, tmp.path(), false).unwrap();
    let folder = tmp.path().join(&r.folder);
    fs::write(folder.join("~$Продажи.xlsx"), b"Office").unwrap();
    for format in Format::ALL {
        d.open_result(b.ticket, format, |p| {
            assert_eq!(p, folder.join(format.name()));
            Ok(())
        })
        .unwrap();
    }
    assert!(d.open_result(b.ticket + 1, Format::Pdf, nope).is_err());
    fs::write(folder.join("Продажи.xlsx"), b"changed").unwrap();
    assert!(d.open_result(b.ticket, Format::Pdf, nope).is_err());
    d.close();
    assert!(d.open_result(b.ticket, Format::Xlsx, nope).is_err());
}

#[test]
fn repair_one_step_creates_one_output() {
    use mika_core::{
        recovery::{Receipts, State},
        storage::Db,
    };
    let input = tempdir().unwrap();
    let selected = sample(input.path(), false);
    let out = tempdir().unwrap();
    let store = tempdir().unwrap();
    let path = store.path().join("runs.sqlite");
    let mut desk = Desk::open(order(), selected.clone()).unwrap();
    desk.assess(0, "2026-03").unwrap();
    let result = desk.stage_bundle(vec![]).unwrap();
    let dir = out.path().join(&result.folder);
    let id;
    {
        let db = Db::open(&path).unwrap();
        let receipts = Receipts::new(&db);
        assert!(receipts.rows().unwrap().is_empty());
        let history = History {
            db: &db,
            version: None,
        };
        let commit = |cut| {
            move |i: usize, _: &Path| {
                if i == cut {
                    Err(Error::Stopped)
                } else {
                    Ok(())
                }
            }
        };
        assert!(desk
            .recorded(result.ticket, out.path(), false, history, commit(2))
            .is_err());
        assert!(empty(out.path()));
        assert_eq!(receipts.rows().unwrap()[0].state, State::NotDone);
        assert!(desk
            .recorded(result.ticket, out.path(), false, history, commit(6))
            .is_err());
        assert!(dir.is_dir());
        let row = receipts.rows().unwrap().remove(0);
        assert_eq!(row.state, State::Unknown);
        id = row.id;
    }
    drop(desk);
    let db = Db::open(&path).unwrap();
    let history = History {
        db: &db,
        version: None,
    };
    let mut again = Desk::open(order(), selected).unwrap();
    again.assess(0, "2026-03").unwrap();
    let v = again.stage_bundle(vec![]).unwrap();
    assert!(matches!(
        again.commit_recorded(v.ticket, out.path(), true, history, || true),
        Err(Error::CheckFirst)
    ));
    assert_eq!(fs::read_dir(out.path()).unwrap().count(), 1);
    assert!(verify_output(&db, id, &dir, || false).is_err());
    let copy = store.path().join(&result.folder);
    fs::create_dir(&copy).unwrap();
    for f in Format::ALL {
        fs::copy(dir.join(f.name()), copy.join(f.name())).unwrap();
    }
    assert!(!verify_output(&db, id, &copy, || true).unwrap());
    let changed = dir.join(Format::Docx.name());
    let original = fs::read(&changed).unwrap();
    fs::write(&changed, vec![0; original.len()]).unwrap();
    assert!(!verify_output(&db, id, &dir, || true).unwrap());
    assert_eq!(Receipts::new(&db).rows().unwrap()[0].state, State::Unknown);
    fs::write(&changed, &original).unwrap();
    assert!(verify_output(&db, id, &dir, || true).unwrap());
    assert_eq!(
        Receipts::new(&db).rows().unwrap()[0].state,
        State::Confirmed
    );
    let matched = again
        .commit_recorded(v.ticket, out.path(), false, history, || true)
        .unwrap();
    assert!(matched.reused);
    assert_eq!(fs::read_dir(out.path()).unwrap().count(), 1);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 4);
}

#[test]
fn do_not_grant_anything_to_a_recovered_destination() {
    use mika_core::{
        recovery::{Receipts, State},
        storage::Db,
    };
    let input = tempdir().unwrap();
    let selected = sample(input.path(), false);
    let out = tempdir().unwrap();
    let db = Db::open_in_memory().unwrap();
    let history = History {
        db: &db,
        version: None,
    };
    let mut desk = Desk::open(order(), selected).unwrap();
    desk.assess(0, "2026-03").unwrap();
    let result = desk.stage_bundle(vec![]).unwrap();
    let dir = out.path().join(&result.folder);
    let receipt = desk
        .commit_recorded(result.ticket, out.path(), false, history, || true)
        .unwrap();
    assert!(!receipt.reused);
    let row = Receipts::new(&db).rows().unwrap().remove(0);
    assert_eq!(row.state, State::Confirmed);
    assert!(verify_output(&db, row.id, &dir, || true).unwrap());
    fs::write(dir.join(Format::Pdf.name()), b"other data").unwrap();
    assert!(!verify_output(&db, row.id, &dir, || true).unwrap());
    assert!(desk
        .commit_recorded(result.ticket, out.path(), false, history, || true)
        .is_err());
    assert_eq!(fs::read_dir(out.path()).unwrap().count(), 1);
}

#[test]
fn an_exit_after_real_promotion_does_not_create_a_second_directory() {
    use mika_core::{
        recovery::{Receipts, State},
        storage::Db,
    };
    use std::process::Command;
    const CHILD: &str = "MIKA_TEST_EXIT_AFTER_BUNDLE";
    if std::env::var_os(CHILD).is_some() {
        let root = std::env::current_dir().unwrap();
        assert!(root
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("mika-promotion-"));
        assert_eq!(
            fs::read(root.join("fixture")).unwrap(),
            b"empty-test-destination"
        );
        let db = Db::open(&root.join("receipts.db")).unwrap();
        let mut desk = Desk::open(order(), sample(&root.join("input"), false)).unwrap();
        desk.assess(0, "2026-03").unwrap();
        let v = desk.stage_bundle(vec![]).unwrap();
        let h = History {
            db: &db,
            version: None,
        };
        let _ = desk.recorded(v.ticket, &root.join("output"), false, h, |i, _| {
            if i == 6 {
                std::process::exit(79)
            }
            Ok(())
        });
        panic!("the child did not reach the promotion")
    }
    let home = tempfile::Builder::new()
        .prefix("mika-promotion-")
        .tempdir()
        .unwrap();
    let root = home.path();
    fs::write(root.join("fixture"), b"empty-test-destination").unwrap();
    fs::create_dir(root.join("input")).unwrap();
    fs::create_dir(root.join("output")).unwrap();
    let child=Command::new(std::env::current_exe().unwrap())
        .current_dir(root)
        .arg("--exact")
        .arg("papers::bundle::tests::an_exit_after_real_promotion_does_not_create_a_second_directory")
        .env(CHILD,"1").output().unwrap();
    assert_eq!(
        child.status.code(),
        Some(79),
        "{} {}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr)
    );
    let db = Db::open(&root.join("receipts.db")).unwrap();
    let ledger = Receipts::new(&db);
    let row = ledger.rows().unwrap().remove(0);
    assert_eq!(row.state, State::Unknown);
    let parent = root.join("output");
    let actual = fs::read_dir(&parent)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert!(verify_output(&db, row.id, &actual, || true).unwrap());
    assert_eq!(ledger.rows().unwrap()[0].state, State::Confirmed);
    assert_eq!(fs::read_dir(parent).unwrap().count(), 1);
    assert_eq!(fs::read_dir(actual).unwrap().count(), 4);
}
