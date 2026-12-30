use super::*;
use crate::table_ocr::tests::invoice;
use pdf::tests::sample;

// Substitute just the Windows renderer and OCR engine. The input PDF, page
// selection, language/rotation choice, coordinates and review are real.
struct LocalReader(u32);
impl Reader for LocalReader {
    fn count(&self) -> u32 {
        self.0
    }
    fn installed(&self) -> Vec<Language> {
        vec![Language::Ru, Language::En]
    }
    fn render(&self, i: usize) -> Result<Raster, Status> {
        if i == 3 {
            return Err(Status::Render);
        }
        let (w, h) = if i == 1 { (400, 600) } else { (600, 400) };
        Raster::new(w, h, vec![70 + i as u8; (w * h * 3) as usize])
    }
    fn recognize(&self, frame: &Raster, language: Language) -> Result<Ocr, Status> {
        let words = match (frame.rgb[0], language) {
            (70, Language::En) => vec![OcrWord {
                text: "Order 017".into(),
                line: 0,
                x: 20.,
                y: 50.,
                w: 85.,
                h: 20.,
            }],
            (71, Language::Ru) if frame.w == 600 => invoice(false),
            (72, Language::Ru) => invoice(false),
            (74, Language::En) => vec![OcrWord {
                text: "100".into(),
                line: 0,
                x: 20.,
                y: 50.,
                w: 30.,
                h: 18.,
            }],
            _ => vec![],
        };
        Ok(Ocr { words, angle: 0. })
    }
}

#[test]
fn mixed_pdf_tracks_missing_pages_and_ambiguous_cells() {
    let jpeg_page = b"q 600 0 0 400 0 0 cm /Im Do Q";
    let data = sample(&[
        b"BT /F 12 Tf 100 100 Td (Order 017) Tj ET",
        jpeg_page,
        jpeg_page,
        jpeg_page,
        b"/Im Do BT /F 12 Tf 3 Tr (100) Tj ET",
        b"BT /F 12 Tf (tail) Tj ET",
    ]);
    let doc = Pdf::open(&data).unwrap();
    let mut scan = read_pages(&LocalReader(6), Some(&doc), 2, None, 5, &|| true).unwrap();
    assert_eq!((scan.total, scan.pages.len()), (6, 5));
    assert!(!scan.ready);
    let first = &scan.pages[0];
    assert_eq!(first.layer, TextLayer::Verified);
    assert_eq!(first.language, Some(Language::En));
    assert_eq!(first.text.matches("017").count(), 1);
    let second = &scan.pages[1];
    assert_eq!(second.turn, 90);
    assert_eq!(second.language, Some(Language::Ru));
    let amount = &second.rows[1].cells[3];
    assert_eq!(
        amount.original,
        Rect {
            x: 78,
            y: 104,
            w: 21,
            h: 76
        }
    );
    assert!(amount.value().is_none());
    assert!(scan.pages[2].rows[0].repeated);
    assert!(!scan.pages[2].rows[1].repeated);
    assert_eq!(scan.pages[3].number, 4);
    assert_eq!(scan.pages[3].status, Status::Render);
    assert_eq!(scan.pages[4].text.trim(), "100");
    assert_eq!(scan.pages[4].layer, TextLayer::Verified);
    assert!(scan.export(true).is_err());
    let unaffected = scan.pages[2].rows.clone();
    scan.confirm(2, [1, 3], "96 200").unwrap();
    assert_eq!(
        scan.pages[1].rows[1].check.as_ref().unwrap().matches,
        Some(true)
    );
    assert_eq!(scan.pages[2].rows, unaffected);
    assert!(scan.confirm(2, [1, 3], "bad\nvalue").is_err());
    assert!(scan.confirm(0, [1, 3], "anything").is_err());
    assert!(scan.export(false).is_err());
}

#[test]
fn a_conflicting_invisible_layer_is_not_an_extra_row_or_a_source_of_secrets() {
    let data = sample(&[b"/Im Do BT /F 12 Tf 3 Tr (private-marker) Tj ET"]);
    let doc = Pdf::open(&data).unwrap();
    let scan = read_pages(&LocalReader(1), Some(&doc), 0, None, 60, &|| true).unwrap();
    assert_eq!(scan.pages[0].layer, TextLayer::Different);
    assert_eq!(scan.pages[0].rows.len(), 1);
    assert!(
        !scan.ready
            && !serde_json::to_string(&scan)
                .unwrap()
                .contains("private-marker")
    );
}

#[test]
fn cancellation_between_pages_drops_the_whole_late_response() {
    let live = std::cell::Cell::new(0);
    let result = read_pages(&LocalReader(3), None, 0, None, 60, &|| {
        live.set(live.get() + 1);
        live.get() < 3
    });
    assert!(matches!(result, Err(Error::Stopped)));
}

#[test]
fn reviewed_rows_export_as_text_and_delimited_cells_without_double_headers() {
    let mut scan = read_pages(&LocalReader(3), None, 0, None, 60, &|| true).unwrap();
    assert!(!scan.ready);
    scan.confirm(2, [1, 3], "96 200").unwrap();
    assert!(!scan.ready);
    scan.confirm(3, [1, 3], "96 200").unwrap();
    assert!(scan.ready);
    let csv = String::from_utf8(scan.export(true).unwrap()).unwrap();
    assert_eq!(csv.matches("Кол.").count(), 1);
    assert_eq!(csv.matches("017;4;24 050;96 200").count(), 2);
    assert_eq!(
        String::from_utf8(scan.export(false).unwrap())
            .unwrap()
            .matches("96 200")
            .count(),
        2
    );
    scan.confirm(2, [1, 3], "10").unwrap();
    assert!(!scan.ready);
}

#[test]
fn absent_language_is_distinct_from_an_empty_or_failed_page() {
    struct NoRu;
    impl Reader for NoRu {
        fn count(&self) -> u32 {
            1
        }
        fn installed(&self) -> Vec<Language> {
            vec![Language::En]
        }
        fn render(&self, _: usize) -> Result<Raster, Status> {
            LocalReader(1).render(0)
        }
        fn recognize(&self, _: &Raster, _: Language) -> Result<Ocr, Status> {
            panic!("unavailable language")
        }
    }
    let scan = read_pages(&NoRu, None, 0, Some(Language::Ru), 60, &|| true).unwrap();
    assert_eq!(scan.pages[0].status, Status::NoLanguage);
    assert!(!scan.ready);
}

#[test]
fn keyboard_correction_cannot_become_a_csv_expression() {
    let mut scan = read_pages(&LocalReader(2), None, 0, None, 60, &|| true).unwrap();
    scan.confirm(2, [1, 3], "96 200").unwrap();
    scan.confirm(2, [1, 0], "=1+1").unwrap();
    let csv = String::from_utf8(scan.export(true).unwrap()).unwrap();
    assert!(!csv.contains(";=1+1") && !csv.starts_with("=1+1"));
    assert!(csv.contains("'=1+1"));
    assert!(String::from_utf8(scan.export(false).unwrap())
        .unwrap()
        .contains("=1+1"));
}

#[test]
fn no_words_is_blank_only_on_a_white_rendering() {
    struct Empty;
    impl Reader for Empty {
        fn count(&self) -> u32 {
            3
        }
        fn installed(&self) -> Vec<Language> {
            vec![Language::En]
        }
        fn render(&self, index: usize) -> Result<Raster, Status> {
            Raster::new(
                70,
                70,
                vec![if index == 0 { 255 } else { index as u8 }; 14700],
            )
        }
        fn recognize(&self, r: &Raster, _: Language) -> Result<Ocr, Status> {
            if r.rgb[0] == 2 {
                return Err(Status::OcrError);
            }
            Ok(Ocr {
                words: vec![],
                angle: 0.,
            })
        }
    }
    let scan = read_pages(&Empty, None, 0, None, 60, &|| true).unwrap();
    assert_eq!(
        scan.pages.iter().map(|p| p.status).collect::<Vec<_>>(),
        [Status::Blank, Status::Unreadable, Status::OcrError]
    );
}

#[test]
fn one_fragment_authorizes_exactly_one_cell_of_the_same_rendering() {
    let reader = LocalReader(3);
    let mut scan = read_pages(&reader, None, 0, None, 60, &|| true).unwrap();
    let picture = scan.fragment(&reader, 2, Some([1, 3])).unwrap();
    let proof = picture.proof.unwrap();
    assert_eq!(picture.image.mark.unwrap().w, 76);
    assert!(scan.accept(proof + 1, "96 200").is_err());
    let proof = scan
        .fragment(&reader, 2, Some([1, 3]))
        .unwrap()
        .proof
        .unwrap();
    scan.accept(proof, "96 200").unwrap();
    assert!(scan.accept(proof, "97 500").is_err());
    assert_eq!(scan.pages[1].rows[1].cells[3].value(), Some("96 200"));
    assert_eq!(scan.pages[2].rows[1].cells[3].value(), None);
    scan.pages[2].fingerprint = "another rendering".into();
    assert!(matches!(
        scan.fragment(&reader, 3, Some([1, 3])),
        Err(Error::Changed)
    ));
    assert!(scan.fragment(&reader, 2, Some([1, 1000])).is_err());
}

#[test]
fn rereading_a_page_retires_its_pending_crop_not_the_previous_pages_correction() {
    let reader = LocalReader(3);
    let mut scan = read_pages(&reader, None, 0, None, 60, &|| true).unwrap();
    scan.confirm(2, [1, 3], "96 200").unwrap();
    let old = scan
        .fragment(&reader, 3, Some([1, 3]))
        .unwrap()
        .proof
        .unwrap();
    let id = scan.review;
    let page = inspect(&reader, None, 2, Some(Language::Ru), Some(0), &|| true).unwrap();
    scan.replace(page).unwrap();
    assert_ne!(scan.review, id);
    assert!(scan.accept(old, "96 200").is_err());
    assert_eq!(scan.pages[1].rows[1].cells[3].value(), Some("96 200"));
    assert!(scan.pages[2].rows[1].cells[3].value().is_none());
}

#[test]
fn local_second_pass_reads_only_a_questioned_region_and_never_chooses_the_result() {
    struct Region;
    impl Reader for Region {
        fn count(&self) -> u32 {
            1
        }
        fn installed(&self) -> Vec<Language> {
            vec![Language::Ru]
        }
        fn render(&self, _: usize) -> Result<Raster, Status> {
            Raster::new(600, 400, vec![78; 600 * 400 * 3])
        }
        fn recognize(&self, r: &Raster, _: Language) -> Result<Ocr, Status> {
            let words = if r.w < 220 && r.h < 90 {
                vec![OcrWord {
                    line: 0,
                    x: 5.,
                    y: 5.,
                    w: 40.,
                    h: 16.,
                    text: "96200".into(),
                }]
            } else {
                invoice(false)
            };
            Ok(Ocr { words, angle: 0. })
        }
    }
    let mut scan = read_pages(&Region, None, 0, None, 60, &|| true).unwrap();
    let picture = scan.fragment(&Region, 1, Some([1, 3])).unwrap();
    assert_eq!(picture.reread.as_deref(), Some("96200"));
    assert!(!scan.ready);
    assert!(scan.pages[0].rows[1].cells[3].value().is_none());
}

#[test]
fn correcting_a_misread_character_rechecks_only_the_affected_layer() {
    let data = sample(&[b"/Im Do BT /F 12 Tf 3 Tr (Order 018) Tj ET"]);
    let doc = Pdf::open(&data).unwrap();
    let reader = LocalReader(1);
    let mut scan = read_pages(&reader, Some(&doc), 0, None, 60, &|| true).unwrap();
    assert_eq!(scan.pages[0].layer, TextLayer::Different);
    assert!(!scan.ready);
    assert!(!serde_json::to_string(&scan).unwrap().contains("018"));
    let proof = scan
        .fragment(&reader, 1, Some([0, 0]))
        .unwrap()
        .proof
        .unwrap();
    scan.accept(proof, "Order 018").unwrap();
    assert!(scan.ready);
    assert_eq!(
        String::from_utf8(scan.export(false).unwrap())
            .unwrap()
            .trim(),
        "Order 018"
    );
    let proof = scan
        .fragment(&reader, 1, Some([0, 0]))
        .unwrap()
        .proof
        .unwrap();
    scan.accept(proof, "Order 019").unwrap();
    assert!(!scan.ready);
}

#[test]
fn a_table_keeps_its_column_positions_through_continuation_pages() {
    struct Continuation;
    impl Reader for Continuation {
        fn count(&self) -> u32 {
            3
        }
        fn installed(&self) -> Vec<Language> {
            vec![Language::Ru]
        }
        fn render(&self, index: usize) -> Result<Raster, Status> {
            LocalReader(3).render([0, 2, 4][index])
        }
        fn recognize(&self, frame: &Raster, _: Language) -> Result<Ocr, Status> {
            let mut words = invoice(frame.rgb[0] == 74);
            if frame.rgb[0] != 70 {
                words.drain(..4);
            }
            Ok(Ocr { words, angle: 0. })
        }
    }
    let scan = read_pages(&Continuation, None, 0, None, 60, &|| true).unwrap();
    assert!(!scan.pages[1].rows[0].shifted);
    assert_eq!(
        scan.pages[1].rows[0].check.as_ref().unwrap().expected,
        "96200"
    );
    assert!(scan.pages[2].rows[0].shifted);
}

#[test]
fn hidden_text_is_never_an_orientation_or_language_tiebreaker() {
    struct TwoReadings;
    impl Reader for TwoReadings {
        fn count(&self) -> u32 {
            1
        }
        fn installed(&self) -> Vec<Language> {
            vec![Language::Ru, Language::En]
        }
        fn render(&self, _: usize) -> Result<Raster, Status> {
            LocalReader(1).render(0)
        }
        fn recognize(&self, frame: &Raster, lang: Language) -> Result<Ocr, Status> {
            let mut ocr = LocalReader(1).recognize(frame, Language::En)?;
            if lang == Language::Ru {
                ocr.words[0].text = "1".into();
            }
            Ok(ocr)
        }
    }
    let data = sample(&[b"/Im Do BT /F 12 Tf 3 Tr (1) Tj ET"]);
    let doc = Pdf::open(&data).unwrap();
    let scan = read_pages(&TwoReadings, Some(&doc), 0, None, 60, &|| true).unwrap();
    assert_eq!(scan.pages[0].text, "Order 017");
    assert_eq!(scan.pages[0].layer, TextLayer::Different);
    assert!(!scan.ready);
}

#[test]
fn a_case_change_in_a_code_is_a_real_layer_difference() {
    let data = sample(&[b"BT /F 12 Tf (ORDER 017) Tj ET"]);
    let doc = Pdf::open(&data).unwrap();
    let scan = read_pages(&LocalReader(1), Some(&doc), 0, None, 60, &|| true).unwrap();
    assert_eq!(scan.pages[0].layer, TextLayer::Different);
    assert!(!scan.ready);
}

#[test]
fn corrections_cannot_overrun_the_total_review_limit() {
    let mut scan = read_pages(&LocalReader(1), None, 0, None, 60, &|| true).unwrap();
    scan.pages[0].text = "x".repeat(MAX_TEXT - 2);
    assert_eq!(
        scan.confirm(1, [0, 0], &"y".repeat(20)),
        Err(Error::ScanLimit)
    );
    assert_eq!(scan.pages[0].rows[0].cells[0].confirmed, None);
}

#[test]
fn an_oversized_reading_is_not_masked_by_a_sparse_second_language() {
    struct Oversize;
    impl Reader for Oversize {
        fn count(&self) -> u32 {
            1
        }
        fn installed(&self) -> Vec<Language> {
            vec![Language::Ru, Language::En]
        }
        fn render(&self, _: usize) -> Result<Raster, Status> {
            LocalReader(1).render(0)
        }
        fn recognize(&self, frame: &Raster, lang: Language) -> Result<Ocr, Status> {
            if lang == Language::Ru {
                Err(Status::Limit)
            } else {
                LocalReader(1).recognize(frame, lang)
            }
        }
    }
    let scan = read_pages(&Oversize, None, 0, None, 60, &|| true).unwrap();
    assert_eq!(scan.pages[0].status, Status::Limit);
    assert!(!scan.ready);
}

#[test]
fn only_confirmed_fields_can_be_proposed_to_a_form_without_losing_a_leading_zero() {
    let mut scan = read_pages(&LocalReader(2), None, 3, None, 60, &|| true).unwrap();
    scan.confirm(2, [1, 0], "017").unwrap();
    assert!(scan.approved().is_err());
    scan.confirm(2, [1, 3], "96 200 ₽").unwrap();
    let verified = scan.approved().unwrap();
    assert_eq!(verified.len(), 2);
    let amount = &verified[1];
    assert_eq!(
        (amount.file, amount.page, amount.row, amount.column),
        (3, 2, 2, 4)
    );
    assert_eq!(amount.value, "96 200 ₽");
    assert_eq!(amount.compact.as_deref(), Some("96200"));
    assert_eq!(verified[0].value, "017");
    assert!(verified[0].compact.is_none());
    let other = read_pages(&LocalReader(1), None, 3, None, 60, &|| true).unwrap();
    assert!(other.approved().unwrap().is_empty());
}

pub(crate) fn approved_scan(file: usize) -> PageCoverage {
    let mut scan = read_pages(&LocalReader(2), None, file, None, 60, &|| true).unwrap();
    scan.confirm(2, [1, 0], "017").unwrap();
    scan.confirm(2, [1, 3], "96 200 ₽").unwrap();
    scan
}
