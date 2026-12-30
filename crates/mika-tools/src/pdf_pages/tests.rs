use super::*;
use crate::page_layout::pdf::tests::{protected, sample};
use lopdf::{dictionary, text_string, Document, Object, Stream};

pub(crate) fn form() -> Vec<u8> {
    let data = sample(&[
        b"BT /F 18 Tf 40 350 Td (Order details) Tj ET",
        b"BT /F 18 Tf 40 350 Td (Appendix) Tj ET",
        b"BT /F 18 Tf 40 350 Td (Cover) Tj ET",
    ]);
    let mut doc = Document::load_mem(&data).unwrap();
    let pages = doc.get_pages();
    let page = pages[&1];
    let rect = |x: i64, y: i64, w: i64| {
        Object::Array(vec![x.into(), y.into(), (x + w).into(), (y + 22).into()])
    };
    let mut fields = vec![];
    let mut annots = vec![];
    for (i, name) in ["Code", "Revenue"].iter().enumerate() {
        let id = doc.add_object(dictionary! {
            "Type"=>"Annot", "Subtype"=>"Widget", "FT"=>"Tx", "P"=>page,
            "Rect"=>rect(90,290-40*i as i64,130), "T"=>text_string(name),
            "V"=>text_string(""), "Ff"=>2, "F"=>4, "MaxLen"=>50
        });
        fields.push(Object::Reference(id));
        annots.push(Object::Reference(id));
    }
    let states = |doc: &mut Document, on: &str| {
        let mut n = lopdf::Dictionary::new();
        for key in ["Off", on] {
            let appearance=doc.add_object(Stream::new(dictionary!{
                "Type"=>"XObject","Subtype"=>"Form","BBox"=>vec![0.into(),0.into(),22.into(),22.into()]
            },if key=="Off"{vec![]}else{b"0 0 22 22 re S".to_vec()}));
            n.set(key, appearance);
        }
        dictionary! {"N"=>n}
    };
    let ap = states(&mut doc, "Yes");
    let checkbox = doc.add_object(dictionary! {
        "Type"=>"Annot","Subtype"=>"Widget","FT"=>"Btn","P"=>page,"F"=>4,
        "Rect"=>rect(90,200,22),"V"=>"Off","AS"=>"Off","AP"=>ap,"T"=>text_string("Confirmed")
    });
    fields.push(Object::Reference(checkbox));
    annots.push(Object::Reference(checkbox));
    let radio = doc.new_object_id();
    let mut kids = vec![];
    for (x, state) in [(90, "North"), (200, "West")] {
        let ap = states(&mut doc, state);
        let option = doc.add_object(dictionary! {
            "Type"=>"Annot","Subtype"=>"Widget","Parent"=>radio,"F"=>4,"P"=>page,
            "Rect"=>rect(x,155,22),"AS"=>if state=="West" {"West"} else {"Off"},"AP"=>ap
        });
        kids.push(Object::Reference(option));
        annots.push(Object::Reference(option));
    }
    doc.set_object(
        radio,
        dictionary! {
            "FT"=>"Btn","Ff"=>32768,"T"=>text_string("Region"),"Kids"=>kids,"V"=>"West"
        },
    );
    fields.push(Object::Reference(radio));
    let options = vec![
        text_string("Draft"),
        Object::Array(vec![text_string("approved"), text_string("Approved")]),
    ];
    let stage = doc.add_object(dictionary! {
        "Type"=>"Annot","Subtype"=>"Widget","FT"=>"Ch","P"=>page,"F"=>4,
        "Rect"=>rect(90,110,130),"T"=>text_string("Stage"),
        "Opt"=>options,"V"=>text_string("Draft")
    });
    fields.push(Object::Reference(stage));
    annots.push(Object::Reference(stage));
    doc.get_dictionary_mut(page).unwrap().set("Annots", annots);
    let acro = doc.add_object(dictionary! {"Fields"=>fields});
    doc.catalog_mut().unwrap().set("AcroForm", acro);
    let mut bytes = vec![];
    doc.save_to(&mut bytes).unwrap();
    bytes
}

fn pick(file: usize, page: u32, turn: u16) -> Pick {
    Pick { file, page, turn }
}
fn entry(file: usize, field: usize, value: &str) -> Entry {
    Entry {
        file,
        field,
        value: value.into(),
    }
}

fn plan() -> Plan {
    Plan {
        pages: vec![pick(0, 3, 90), pick(0, 1, 0), pick(0, 2, 0)],
        entries: vec![
            entry(0, 0, "017"),
            entry(0, 1, "96200"),
            entry(0, 2, "Yes"),
            entry(0, 3, "North"),
            entry(0, 4, "approved"),
        ],
        overlays: vec![],
    }
}

#[test]
fn pdf_form_values_and_page_order_round_trip() {
    let sources = [Source::open(0, &form()).unwrap()];
    let mut steps = plan();
    let result = assemble_pdf(&steps, &sources).unwrap();
    assert_eq!(
        result
            .pages
            .iter()
            .map(|p| (p.page, p.output, p.turn))
            .collect::<Vec<_>>(),
        [(3, 1, 90), (1, 2, 0), (2, 3, 0)]
    );
    assert_eq!(
        (result.pages[0].width, result.pages[0].height),
        (400., 600.)
    );
    let reopened = Source::open(1, &result.bytes).unwrap();
    let fields = &reopened.fields;
    assert_eq!(
        fields
            .iter()
            .map(|f| (f.name.as_str(), f.value.as_str()))
            .collect::<Vec<_>>(),
        [
            ("Code", "017"),
            ("Revenue", "96200"),
            ("Confirmed", "Yes"),
            ("Region", "North"),
            ("Stage", "approved")
        ]
    );
    assert!(fields.iter().all(|f| f.widgets.iter().all(|w| w.page == 2)));
    assert_eq!(reopened.pdf.layer(0).unwrap().text, "Cover");
    assert_eq!(reopened.pdf.layer(1).unwrap().text, "Order details");
    assert_eq!(reopened.pdf.layer(2).unwrap().text, "Appendix");
    let split_sources = [reopened];
    for page in 1..=3 {
        let copy = assemble_pdf(
            &Plan {
                pages: vec![pick(1, page, 0)],
                ..Default::default()
            },
            &split_sources,
        )
        .unwrap();
        let single = Source::open(2, &copy.bytes).unwrap();
        assert_eq!(single.pdf.ids.len(), 1);
        assert_eq!(single.fields.len(), if page == 2 { 5 } else { 0 });
        if page == 2 {
            assert_eq!(single.fields[0].value, "017");
        }
    }
    steps.entries.remove(0);
    assert!(matches!(
        assemble_pdf(&steps, &sources),
        Err(Error::PdfRequired)
    ));
    steps.entries.insert(0, entry(0, 0, &"8".repeat(47)));
    assert!(matches!(
        assemble_pdf(&steps, &sources),
        Err(Error::PdfOverflow)
    ));
    let mut collision = plan();
    collision.pages.push(pick(1, 1, 0));
    collision
        .entries
        .extend([entry(1, 0, "000"), entry(1, 1, "1")]);
    assert!(matches!(
        assemble_pdf(
            &collision,
            &[
                Source::open(0, &form()).unwrap(),
                Source::open(1, &form()).unwrap()
            ]
        ),
        Err(Error::PdfCollision)
    ));
    assert!(matches!(
        Source::open(0, &protected()),
        Err(Error::PdfProtected)
    ));
}

#[test]
fn flat_text_is_an_overlay_and_keeps_page_space_after_a_turn() {
    let flat = sample(&[b"BT /F 14 Tf 25 25 Td (Blank) Tj ET"]);
    let docs = [Source::open(1, &flat).unwrap()];
    assert!(docs[0].fields.is_empty());
    let mut steps = Plan {
        pages: vec![pick(1, 1, 90)],
        overlays: vec![Overlay {
            file: 1,
            page: 1,
            area: [100, 150, 380, 60],
            size: 15,
            value: "017".into(),
        }],
        ..Default::default()
    };
    let bytes = assemble_pdf(&steps, &docs).unwrap().bytes;
    let reopened = Source::open(2, &bytes).unwrap();
    assert!(reopened.fields.is_empty());
    let text = reopened.pdf.layer(0).unwrap().text;
    assert!(text.contains("Blank") && text.contains("017"));
    steps.overlays[0].value = " 017 ".into();
    let bytes = assemble_pdf(&steps, &docs).unwrap().bytes;
    let reopened = Source::open(2, &bytes).unwrap();
    assert!(reopened.pdf.layer(0).unwrap().text.ends_with(" 017 "));
    steps.overlays[0].area = [790, 150, 380, 60];
    assert!(matches!(
        assemble_pdf(&steps, &docs),
        Err(Error::PdfOverflow)
    ));
    steps.overlays.clear();
    steps.entries.push(entry(1, 0, "017"));
    assert!(matches!(assemble_pdf(&steps, &docs), Err(Error::PdfValue)));
}

#[test]
fn a_partial_selection_cannot_drop_or_duplicate_target_pages() {
    let a = sample(&[b"BT /F 14 Tf (A1) Tj ET", b"BT /F 14 Tf (A2) Tj ET"]);
    let b = sample(&[b"BT /F 14 Tf (B1) Tj ET", b"BT /F 14 Tf (B2) Tj ET"]);
    let sources = [Source::open(1, &a).unwrap(), Source::open(2, &b).unwrap()];
    let mut steps = Plan {
        pages: vec![pick(2, 2, 0), pick(1, 1, 0)],
        ..Default::default()
    };
    let copy = assemble_pdf(&steps, &sources).unwrap();
    let reopened = Source::open(3, &copy.bytes).unwrap();
    assert_eq!(reopened.pdf.layer(0).unwrap().text, "B2");
    assert_eq!(reopened.pdf.layer(1).unwrap().text, "A1");
    assert!(!copy.bytes.windows(2).any(|w| w == b"A2" || w == b"B1"));
    steps.pages.push(pick(2, 2, 0));
    assert!(matches!(
        assemble_pdf(&steps, &sources),
        Err(Error::PdfPage)
    ));
    steps.pages[2] = pick(1, 3, 0);
    assert!(matches!(
        assemble_pdf(&steps, &sources),
        Err(Error::PdfPage)
    ));
    steps.pages[2] = pick(1, 2, 45);
    assert!(matches!(
        assemble_pdf(&steps, &sources),
        Err(Error::PdfPage)
    ));
}

#[test]
fn unsafe_features_signatures_and_unchecked_bookmarks_block_a_copy() {
    for (name, expected) in [
        ("OpenAction", Error::PdfActive),
        ("Outlines", Error::PdfBookmark),
        ("Perms", Error::PdfSignature),
    ] {
        let mut doc = Document::load_mem(&form()).unwrap();
        doc.catalog_mut().unwrap().set(name, dictionary! {});
        let mut bytes = vec![];
        doc.save_to(&mut bytes).unwrap();
        assert_eq!(Source::open(0, &bytes).err(), Some(expected));
    }
    let mut doc = Document::load_mem(&form()).unwrap();
    let id = doc
        .catalog()
        .unwrap()
        .get(b"AcroForm")
        .unwrap()
        .as_reference()
        .unwrap();
    doc.get_dictionary_mut(id)
        .unwrap()
        .set("XFA", text_string("unsupported"));
    let mut bytes = vec![];
    doc.save_to(&mut bytes).unwrap();
    assert_eq!(Source::open(0, &bytes).err(), Some(Error::PdfForm));
}

#[test]
fn a_correct_value_with_a_blank_appearance_fails_independent_readback() {
    let inputs = [Source::open(0, &form()).unwrap()];
    let steps = plan();
    let job = Job::prepare(&steps, &inputs).unwrap();
    for (slot, state) in [(0, None), (2, Some(b"Yes".as_slice()))] {
        let mut built = build::build(&job).unwrap();
        let target = built.ids[1];
        let doc = &mut built.doc;
        let annots = doc
            .get_dictionary(target)
            .unwrap()
            .get(b"Annots")
            .unwrap()
            .as_array()
            .unwrap();
        let id = annots[slot].as_reference().unwrap();
        let ap = doc
            .get_dictionary(id)
            .unwrap()
            .get_deref(b"AP", doc)
            .unwrap()
            .as_dict()
            .unwrap()
            .get(b"N")
            .unwrap();
        let stream = match state {
            Some(state) => ap
                .as_dict()
                .unwrap()
                .get(state)
                .unwrap()
                .as_reference()
                .unwrap(),
            None => ap.as_reference().unwrap(),
        };
        doc.get_object_mut(stream)
            .unwrap()
            .as_stream_mut()
            .unwrap()
            .set_plain_content(b"q Q".to_vec());
        let bytes = encode_pdf(doc).unwrap();
        assert_eq!(check::verify(&job, &built, &bytes), Err(Error::PdfCheck));
    }
}

#[test]
fn reordered_objects_and_edited_values_are_not_the_original_preview() {
    let inputs = [Source::open(0, &form()).unwrap()];
    let steps = plan();
    let job = Job::prepare(&steps, &inputs).unwrap();
    let original = build::build(&job).unwrap();
    let mut swapped = plan();
    swapped.pages.swap(0, 2);
    let bad = assemble_pdf(&swapped, &inputs).unwrap();
    assert_eq!(
        check::verify(&job, &original, &bad.bytes),
        Err(Error::PdfCheck)
    );
    let mut altered = plan();
    altered.entries[0].value = "0170".into();
    let bad = assemble_pdf(&altered, &inputs).unwrap();
    assert_eq!(
        check::verify(&job, &original, &bad.bytes),
        Err(Error::PdfCheck)
    );
}

#[test]
#[ignore = "needs MIKA_TEST_EXAMPLES, MIKA_PDF_CONTROLS and a new MIKA_PDF_RESULTS"]
fn external_controls_cover_ordinary_widgets_and_flat_training_sheet() {
    use std::{fs, path::PathBuf};
    let folder = |key: &str| PathBuf::from(std::env::var_os(key).expect(key));
    let samples = folder("MIKA_TEST_EXAMPLES");
    let input = folder("MIKA_PDF_CONTROLS");
    let out = folder("MIKA_PDF_RESULTS");
    let forms = [
        Source::open(0, &fs::read(input.join("form.pdf")).unwrap()).unwrap(),
        Source::open(1, &fs::read(input.join("appendix.pdf")).unwrap()).unwrap(),
    ];
    let mut steps = plan();
    steps.pages.push(pick(1, 2, 0));
    steps.entries = vec![
        entry(0, 0, "017"),
        entry(0, 1, "96200"),
        entry(0, 2, "Май"),
        entry(0, 3, "Yes"),
        entry(0, 4, "North"),
        entry(0, 5, "review"),
    ];
    let batch = assemble_pdf(&steps, &forms).unwrap();
    let reopened = [Source::open(3, &batch.bytes).unwrap()];
    assert_eq!(reopened[0].fields[2].value, "Май");
    let mut parts = vec![];
    for page in 1..=4 {
        parts.push(
            assemble_pdf(
                &Plan {
                    pages: vec![pick(3, page, 0)],
                    ..Default::default()
                },
                &reopened,
            )
            .unwrap(),
        );
    }
    let flat = Source::open(4, &fs::read(samples.join("04_Формы/Форма.pdf")).unwrap()).unwrap();
    assert!(flat.fields.is_empty());
    let plan = Plan {
        pages: vec![pick(4, 1, 0)],
        overlays: [(329, "017"), (466, "96200")]
            .into_iter()
            .map(|(y, text)| Overlay {
                file: 4,
                page: 1,
                area: [100, y, 440, 51],
                size: 16,
                value: text.into(),
            })
            .collect(),
        ..Default::default()
    };
    let sheet = assemble_pdf(&plan, &[flat]).unwrap();
    fs::create_dir(&out).unwrap();
    fs::write(out.join("review.pdf"), batch.bytes).unwrap();
    for (index, part) in parts.into_iter().enumerate() {
        fs::write(out.join(format!("split-{}.pdf", index + 1)), part.bytes).unwrap();
    }
    fs::write(out.join("flat.pdf"), sheet.bytes).unwrap();
}

#[test]
fn a_control_name_cannot_be_another_fields_group() {
    let mut doc = Document::load_mem(&form()).unwrap();
    let root = doc
        .catalog()
        .unwrap()
        .get(b"AcroForm")
        .unwrap()
        .as_reference()
        .unwrap();
    let children = doc
        .get_dictionary(root)
        .unwrap()
        .get(b"Fields")
        .unwrap()
        .as_array()
        .unwrap();
    let first = children[0].as_reference().unwrap();
    let group = doc.add_object(dictionary! {
        "T"=>text_string("revenue"),"Kids"=>vec![Object::Reference(first)]
    });
    doc.get_dictionary_mut(first).unwrap().set("Parent", group);
    doc.get_dictionary_mut(root)
        .unwrap()
        .get_mut(b"Fields")
        .unwrap()
        .as_array_mut()
        .unwrap()[0] = Object::Reference(group);
    let mut bytes = vec![];
    doc.save_to(&mut bytes).unwrap();
    assert!(matches!(Source::open(0, &bytes), Err(Error::PdfCollision)));
}

#[test]
fn repeated_option_lists_have_a_shared_size_limit() {
    let mut doc = Document::load_mem(&sample(&[b"q Q"])).unwrap();
    let page = doc.get_pages()[&1];
    let options = doc.add_object(Object::Array(
        (0..256).map(|i| text_string(&format!("item{i}"))).collect(),
    ));
    let mut fields = vec![];
    for i in 0..5 {
        let y = 100 + i * 35;
        let widget = doc.add_object(dictionary! {
            "Type"=>"Annot","Subtype"=>"Widget","FT"=>"Ch",
            "P"=>page,"F"=>4,"T"=>text_string(&format!("List{i}")),
            "Rect"=>vec![90.into(),y.into(),260.into(),(y+22).into()],
            "Opt"=>options
        });
        fields.push(Object::Reference(widget));
    }
    doc.get_dictionary_mut(page)
        .unwrap()
        .set("Annots", fields.clone());
    doc.catalog_mut()
        .unwrap()
        .set("AcroForm", dictionary! {"Fields"=>fields});
    let mut bytes = vec![];
    doc.save_to(&mut bytes).unwrap();
    assert!(matches!(Source::open(0, &bytes), Err(Error::PdfLimit)));
}
