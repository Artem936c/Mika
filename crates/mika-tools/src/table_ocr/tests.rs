use super::*;

pub fn invoice(shift: bool) -> Vec<OcrWord> {
    let mut v = vec![];
    let mut put = |y: f32, x: f32, t: &str| {
        v.push(OcrWord {
            line: v.len() as u32,
            text: t.into(),
            x,
            y,
            w: 10. * t.chars().count() as f32,
            h: 18.,
        })
    };
    for (x, t) in [
        (20., "Код"),
        (150., "Кол."),
        (250., "Цена"),
        (420., "Сумма"),
    ] {
        put(40., x, t)
    }
    put(79., 20., "017");
    put(80., 150., "4");
    let dx = if shift { 70. } else { 0. };
    put(82., 250. + dx, "24");
    put(80., 278. + dx, "050");
    put(80., 420., "96");
    put(81., 448., "2ОО");
    put(78., 486., "₽");
    put(120., 20., "018");
    put(120., 150., "2,5");
    put(120., 250., "4,10");
    put(120., 420., "10,25");
    v
}

#[test]
fn separate_ocr_lines_join_by_baseline_without_inferring_ambiguous_digits() {
    let mut rows = layout(invoice(false), 600, 400, 0, 0.).unwrap();
    classify(&mut rows, None, 600);
    assert_eq!(rows.len(), 3);
    let row = &rows[1];
    assert_eq!(row.cells.len(), 4);
    assert_eq!(&row.cells[0].text, "017");
    assert_eq!(&row.cells[2].text, "24 050");
    let amount = &row.cells[3];
    assert_eq!(amount.text, "96 2ОО ₽");
    assert_eq!(amount.suggestion.as_deref(), Some("96 200 ₽"));
    assert_eq!(amount.value(), None);
    assert_eq!(row.check.as_ref().unwrap().expected, "96200");
    assert_eq!(row.check.as_ref().unwrap().matches, None);
    assert_eq!(rows[2].check.as_ref().unwrap().matches, Some(true));
    assert_eq!(rows[2].check.as_ref().unwrap().expected, "10.25");
    assert_eq!(
        amount.area,
        Rect {
            x: 420,
            y: 78,
            w: 76,
            h: 21
        }
    );
    assert_eq!(amount.original, amount.area);
}
#[test]
fn a_moved_column_and_a_merged_row_do_not_become_silent_totals() {
    let mut rows = layout(invoice(true), 600, 400, 0, 0.).unwrap();
    classify(&mut rows, None, 600);
    assert!(rows[1].shifted);
    assert!(!rows[2].shifted);
    let mut merged = invoice(false);
    merged.retain(|w| w.text != "4");
    let mut rows = layout(merged, 600, 400, 0, 0.).unwrap();
    classify(&mut rows, None, 600);
    assert!(rows[1].shifted);
    assert!(rows[1].check.is_none());
}
#[test]
fn duplicate_geometry_does_not_drop_a_real_repeated_record() {
    let mut v = invoice(false);
    let last = v[v.len() - 4..].to_vec();
    v.extend(last.clone());
    v.extend(last.into_iter().map(|mut w| {
        w.y += 40.;
        w
    }));
    let rows = layout(v, 600, 400, 0, 0.).unwrap();
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[2].cells.len(), 4);
    assert_eq!(rows[2].cells[0].text, rows[3].cells[0].text);
}

#[test]
fn missing_decimal_digit_or_clipped_character_does_not_round_into_a_match() {
    let mut v = invoice(false);
    v.last_mut().unwrap().text = "10,251".into();
    let mut rows = layout(v.clone(), 600, 400, 0, 0.).unwrap();
    classify(&mut rows, None, 600);
    assert_ne!(rows[2].check.as_ref().and_then(|c| c.matches), Some(true));
    v.last_mut().unwrap().w = 400.;
    assert_eq!(layout(v, 600, 400, 0, 0.), Err(Status::Clipped));
}
#[test]
fn no_digit_suggestion_inside_prose_or_when_a_quantity_only_looks_similar() {
    let mut v = invoice(false);
    v[4].text = "LO17".into();
    v[5].text = "О".into();
    let mut rows = layout(v, 600, 400, 0, 0.).unwrap();
    classify(&mut rows, None, 600);
    assert!(rows[1].cells[0].suggestion.is_none());
    assert!(rows[1].check.is_none());
}

#[test]
fn numeric_neighbors_without_price_headers_are_not_invoices() {
    let mut words = invoice(false);
    for (word, label) in words.iter_mut().zip(["Code", "Mon", "Tue", "Wed"]) {
        word.text = label.to_string();
    }
    let mut rows = layout(words, 600, 400, 0, 0.).unwrap();
    classify(&mut rows, None, 600);
    assert!(rows[2].check.is_none());
    assert!(rows[2].ready());
}

#[test]
fn the_quantity_column_can_precede_a_separate_unit() {
    let mut words = invoice(false);
    for (i, text) in [
        (0, "Qty"),
        (1, "Unit"),
        (2, "Price"),
        (3, "Total"),
        (4, "4"),
        (5, "pcs"),
    ] {
        words[i].text = text.into();
    }
    let mut rows = layout(words, 600, 400, 0, 0.).unwrap();
    classify(&mut rows, None, 600);
    assert_eq!(
        rows[1].check.as_ref().map(|c| c.expected.as_str()),
        Some("96200")
    );
    assert_eq!(rows[1].cells[3].value(), None);
}

#[test]
fn a_malformed_decimal_in_an_invoice_stays_blocked() {
    let mut words = invoice(false);
    words.last_mut().unwrap().text = "10,251".into();
    let mut rows = layout(words, 600, 400, 0, 0.).unwrap();
    classify(&mut rows, None, 600);
    assert!(!rows[2].ready());
}

#[test]
fn a_line_of_labels_in_the_body_does_not_replace_the_header() {
    let mut words = invoice(false);
    words.retain(|w| w.y < 60. || w.y > 110.);
    let mut labels = words[..4].to_vec();
    for (word, text) in labels.iter_mut().zip(["A", "B", "C", "D"]) {
        word.text = text.into();
        word.y += 40.;
    }
    words.extend(labels);
    let mut rows = layout(words, 600, 400, 0, 0.).unwrap();
    classify(&mut rows, None, 600);
    assert!(rows[0].header);
    assert!(!rows[1].header);
    assert!(!rows[1].ready());
    assert_eq!(rows[2].check.as_ref().unwrap().expected, "10.25");
}

#[test]
fn standard_invoice_headers_accept_units_and_keep_decimal_precision() {
    let mut words = invoice(false);
    words[1].text = "Кол-во, шт.".into();
    words[2].text = "Цена, ₽".into();
    words[3].text = "Сумма, ₽".into();
    words[5].text = "4 шт.".into();
    let mut rows = layout(words, 600, 400, 0, 0.).unwrap();
    classify(&mut rows, None, 600);
    assert_eq!(rows[1].check.as_ref().unwrap().expected, "96200");
    assert_eq!(rows[2].check.as_ref().unwrap().expected, "10.25");
    assert_eq!(rows[2].check.as_ref().unwrap().matches, Some(true));
}

#[test]
fn identical_text_records_on_two_pages_are_never_dropped_as_headers() {
    let mut words = invoice(false);
    words.truncate(4);
    for (word, text) in words.iter_mut().zip(["Anna", "Ufa", "Olga", "Kazan"]) {
        word.text = text.into();
    }
    for word in &mut words[2..] {
        word.y = 88.;
        word.x -= 230.;
    }
    let mut rows = layout(words, 600, 400, 0, 0.).unwrap();
    let previous = classify(&mut rows, None, 600);
    classify(&mut rows, previous, 600);
    assert!(!rows[0].repeated);
}
