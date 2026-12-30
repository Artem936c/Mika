//! The ordinary unit suite needs no OS renderer. The opt-in controls use a
//! real image, AcroForm, layers, incremental history and independent OCR.
use super::*;
use crate::{
    page_layout::{pdf::tests::sample, Ocr, Status},
    pdf_pages::encode_pdf,
    pdf_verify::verify_redaction,
    sys::OcrWord,
};
use lopdf::{dictionary, text_string, Document, IncrementalDocument, Object, Stream};

pub(crate) const TOKEN: &str = "ORCHID947";

pub(crate) fn seeded() -> Vec<u8> {
    let bytes = sample(&[b"BT /F 14 Tf 50 325 Td (017 96200) Tj 0 -60 Td (ORCHID947) Tj 3 Tr (ORCHID947) Tj ET q 94 0 0 16 50 84 cm /Im Do Q"]);
    let mut doc = Document::load_mem(&bytes).unwrap();
    let page = doc.get_pages()[&1];
    let widget = doc.add_object(dictionary! {
        "Type"=>"Annot","Subtype"=>"Widget","FT"=>"Tx","P"=>page,
        "T"=>text_string("Contact"),"V"=>text_string(TOKEN),"F"=>4,
        "Rect"=>vec![50.into(),180.into(),190.into(),202.into()]
    });
    let comment = doc.add_object(dictionary! {
        "Type"=>"Annot","Subtype"=>"Text","Contents"=>text_string(TOKEN),"P"=>page,
        "Rect"=>vec![315.into(),60.into(),355.into(),75.into()]
    });
    doc.get_dictionary_mut(page).unwrap().set(
        "Annots",
        vec![Object::Reference(widget), Object::Reference(comment)],
    );
    let file = doc.add_object(Stream::new(
        dictionary! {"Type"=>"EmbeddedFile"},
        TOKEN.as_bytes().to_vec(),
    ));
    let spec = doc.add_object(
        dictionary! {"Type"=>"Filespec","F"=>text_string("test.txt"),"EF"=>dictionary!{"F"=>file}},
    );
    let layer = doc.add_object(dictionary! {"Type"=>"OCG","Name"=>text_string(TOKEN)});
    let catalog = doc.catalog_mut().unwrap();
    catalog.set(
        "AcroForm",
        dictionary! {"Fields"=>vec![Object::Reference(widget)]},
    );
    catalog.set("Names",dictionary!{"EmbeddedFiles"=>dictionary!{"Names"=>vec![text_string("test.txt"),Object::Reference(spec)]}});
    catalog.set(
        "OCProperties",
        dictionary! {"OCGs"=>vec![Object::Reference(layer)]},
    );
    let meta = doc.add_object(dictionary! {"Author"=>text_string(&format!("old {TOKEN}"))});
    doc.trailer.set("Info", meta);
    let old = encode_pdf(&mut doc).unwrap();
    let latest = Document::load_mem(&old).unwrap();
    let mut updated = IncrementalDocument::create_from(old, latest);
    updated
        .new_document
        .set_object(meta, dictionary! {"Title"=>text_string(TOKEN)});
    let mut bytes = vec![];
    updated.save_to(&mut bytes).unwrap();
    assert_eq!(bytes.windows(5).filter(|s| *s == b"%%EOF").count(), 2);
    bytes
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Mode {
    Source,
    Clean,
    Disabled,
    Error,
    Residual,
    Lost,
    Region,
    Empty,
}

pub(crate) struct Painted {
    frame: Raster,
    mode: Mode,
}
impl Painted {
    pub(crate) fn source() -> Self {
        let mut rgb = vec![255; 600 * 400 * 3];
        for (x, y, w, h) in [
            (50, 60, 32, 16),
            (160, 60, 58, 16),
            (50, 120, 94, 16),
            (56, 200, 94, 16),
            (50, 300, 94, 16),
        ] {
            for v in y..y + h {
                for u in x..x + w {
                    let pos = (v * 600 + u) * 3;
                    rgb[pos..pos + 3].copy_from_slice(&[24, 31, 73]);
                }
            }
        }
        Self {
            frame: Raster::new(600, 400, rgb).unwrap(),
            mode: Mode::Source,
        }
    }

    pub(crate) fn reopen(data: &[u8], mode: Mode) -> Self {
        use std::io::Read;
        let parsed = Document::load_mem(data).unwrap();
        let image = parsed
            .objects
            .values()
            .filter_map(|o| o.as_stream().ok())
            .find(|s| s.dict.get(b"Subtype").and_then(Object::as_name).ok() == Some(b"Image"))
            .unwrap();
        let mut rgb = vec![];
        flate2::read::ZlibDecoder::new(&image.content[..])
            .read_to_end(&mut rgb)
            .unwrap();
        Self {
            frame: Raster::new(600, 400, rgb).unwrap(),
            mode,
        }
    }
}
impl Reader for Painted {
    fn count(&self) -> u32 {
        1
    }
    fn installed(&self) -> Vec<Language> {
        if self.mode == Mode::Disabled {
            vec![]
        } else {
            vec![Language::En]
        }
    }
    fn render(&self, index: usize) -> Result<Raster, Status> {
        if index == 0 {
            Ok(self.frame.clone())
        } else {
            Err(Status::Render)
        }
    }
    fn recognize(&self, frame: &Raster, _lang: Language) -> Result<Ocr, Status> {
        if self.mode == Mode::Error {
            return Err(Status::OcrError);
        }
        let mut words = vec![];
        if frame.w == 600 && self.mode != Mode::Empty {
            let mut put = |text: &str, x: u32, y: u32, w: u32| {
                words.push(OcrWord {
                    text: text.into(),
                    line: y,
                    x: x as f32,
                    y: y as f32,
                    w: w as f32,
                    h: 16.,
                })
            };
            put(
                if self.mode == Mode::Lost {
                    "90170"
                } else if self.mode == Mode::Region {
                    "O17"
                } else {
                    "017"
                },
                50,
                60,
                32,
            );
            put("96200", 160, 60, 58);
            if self.mode == Mode::Source {
                put(TOKEN, 50, 120, 94);
                put("ORCHID", 50, 300, 62);
                put("947", 112, 300, 32)
            }
            if self.mode == Mode::Residual {
                put("or-Chid", 50, 300, 62);
                put("947", 112, 300, 32)
            }
        }
        if self.mode == Mode::Region && (frame.w, frame.h) == (40, 24) {
            words.push(OcrWord {
                text: "017".into(),
                line: 0,
                x: 4.,
                y: 4.,
                w: 32.,
                h: 16.,
            });
        }
        Ok(Ocr { words, angle: 0. })
    }
}

fn proposed() -> (Inspection, Plan, Painted) {
    let pdf = Pdf::open(&seeded()).unwrap();
    let source = Painted::source();
    let review = inspect(&pdf, &source, &|| true).unwrap();
    let plan = review
        .find(&[TOKEN.into()], &["017".into(), "96200".into()])
        .unwrap();
    (review, plan, source)
}

#[test]
fn redaction_blocks_residual_or_unchecked_content() {
    let (review, plan, source) = proposed();
    assert!(plan.pages[0].text && plan.pages[0].field && plan.pages[0].image);
    assert!(plan.pages[0].areas.len() >= 3);
    let draft = redact_copy(&review, &plan, &[], &source, &|| true).unwrap();
    let good = Painted::reopen(&draft.bytes, Mode::Clean);
    let verify = |bytes: &[u8], reader: &dyn Reader| {
        verify_redaction(bytes, &draft.expectations, reader, &|| true)
    };

    // A plausible rendering cannot vouch for a recoverable old object.
    let mut covered = Document::load_mem(&seeded()).unwrap();
    let page = covered.get_pages()[&1];
    covered
        .add_page_contents(page, b"q 0 g 0 0 220 300 re f Q".to_vec())
        .unwrap();
    let covered = encode_pdf(&mut covered).unwrap();
    assert!(verify(&covered, &good).is_err());

    for mode in [
        Mode::Disabled,
        Mode::Error,
        Mode::Residual,
        Mode::Lost,
        Mode::Empty,
    ] {
        assert!(verify(&draft.bytes, &Painted::reopen(&draft.bytes, mode)).is_err());
    }
    let report = verify(&draft.bytes, &good).unwrap();
    assert_eq!((report.pages, report.kept), (1, 2));
    let json = serde_json::to_string(&report).unwrap();
    assert!([TOKEN, "017", "96200"]
        .iter()
        .all(|term| !json.contains(term)));
    let layer = Pdf::open(&draft.bytes).unwrap().layer(0).unwrap();
    assert!(layer.image && layer.text.is_empty());
    for (x, y, removed) in [
        (60, 70, false),
        (178, 70, false),
        (60, 128, true),
        (78, 209, true),
        (117, 310, true),
    ] {
        let i = (y * 600 + x) * 3;
        let pixel = &good.frame.rgb[i..i + 3];
        if removed {
            assert_eq!(pixel, [0; 3])
        } else {
            assert_eq!(pixel, &source.frame.rgb[i..i + 3])
        }
    }
    assert!(!draft
        .expectations
        .name_guard()
        .allows_name("to_or-chid_947.pdf"));
    assert!(draft.expectations.name_guard().allows_name("copy.pdf"));
}

#[test]
fn a_fresh_document_cannot_hide_files_comments_or_previous_revisions() {
    let (review, plan, source) = proposed();
    let copy = redact_copy(&review, &plan, &[], &source, &|| true).unwrap();
    let reader = Painted::reopen(&copy.bytes, Mode::Clean);
    let blocked = |bytes: &[u8]| {
        assert!(verify_redaction(bytes, &copy.expectations, &reader, &|| true).is_err())
    };
    let mut extra = copy.bytes.clone();
    extra.extend_from_slice(b"\n% unrelated data\n");
    blocked(&extra);
    for name in [
        "Metadata",
        "Names",
        "OpenAction",
        "OCProperties",
        "AcroForm",
        "Annots",
    ] {
        let mut pdf = Document::load_mem(&copy.bytes).unwrap();
        pdf.catalog_mut().unwrap().set(name, text_string(TOKEN));
        blocked(&encode_pdf(&mut pdf).unwrap());
    }
    let mut pdf = Document::load_mem(&copy.bytes).unwrap();
    pdf.add_object(text_string(TOKEN));
    blocked(&encode_pdf(&mut pdf).unwrap());
    let mut pdf = Document::load_mem(&copy.bytes).unwrap();
    pdf.trailer
        .set("Info", dictionary! {"Title"=>text_string(TOKEN)});
    blocked(&encode_pdf(&mut pdf).unwrap());
    let mut page = Painted::reopen(&copy.bytes, Mode::Clean);
    page.frame.rgb.fill(255);
    assert!(verify_redaction(&copy.bytes, &copy.expectations, &page, &|| true).is_err());
    assert!(verify_redaction(&copy.bytes, &copy.expectations, &reader, &|| false).is_err());
}

#[test]
fn a_review_is_bound_to_visible_pixels_and_a_lossless_selection() {
    let (review, plan, mut source) = proposed();
    assert!(review.find(&[], &[]).is_err());
    assert!(review.find(&[TOKEN.into()], &[TOKEN.into()]).is_err());
    let bad = Extra {
        page: 1,
        target: 0,
        area: [300, 900, 770, 122],
    };
    assert!(redact_copy(&review, &plan, &[bad], &source, &|| true).is_err());
    assert!(redact_copy(&review, &plan, &[], &source, &|| false).is_err());
    source.frame.rgb[0] = 10;
    assert!(matches!(
        redact_copy(&review, &plan, &[], &source, &|| true),
        Err(Error::Changed)
    ));
}

#[test]
fn a_number_can_be_confirmed_by_fresh_region_ocr_without_changing_letters() {
    let (review, plan, source) = proposed();
    let copy = redact_copy(&review, &plan, &[], &source, &|| true).unwrap();
    let reader = Painted::reopen(&copy.bytes, Mode::Region);
    let verified = verify_redaction(&copy.bytes, &copy.expectations, &reader, &|| true).unwrap();
    assert_eq!(verified.kept, 2);
}

#[test]
fn redaction_rejects_active_content_and_signed_inputs() {
    let source = Painted::source();
    for (name, error) in [
        ("Perms", Error::PdfSignature),
        ("OpenAction", Error::PdfActive),
    ] {
        let mut doc = Document::load_mem(&seeded()).unwrap();
        doc.catalog_mut().unwrap().set(name, dictionary! {});
        let pdf = Pdf::open(&encode_pdf(&mut doc).unwrap()).unwrap();
        assert_eq!(inspect(&pdf, &source, &|| true).err(), Some(error));
    }
}

#[test]
fn a_manual_mark_cannot_attest_to_an_unreadable_value_elsewhere() {
    let (review, _, reader) = proposed();
    let plan = review.find(&["UNKNOWN877".into()], &[]).unwrap();
    assert_eq!(plan.missing, [0]);
    let extra = [Extra {
        page: 1,
        target: 0,
        area: [700, 100, 90, 70],
    }];
    assert!(matches!(
        redact_copy(&review, &plan, &extra, &reader, &|| true),
        Err(Error::RedactSelection)
    ));
}

#[test]
fn a_single_ocr_difference_is_flagged_and_checked_alongside_the_entered_contact() {
    let (mut review, _, reader) = proposed();
    // The scan dropped one digit. The field and native text remain exact.
    review.pages[0].words[2].key = key("ORCHID94", true);
    review.pages[0].words[4].key = key("94Z", true);
    let plan = review.find(&[TOKEN.into()], &[]).unwrap();
    assert!(plan.pages[0].image && plan.pages[0].areas.len() >= 3);
    let copy = redact_copy(&review, &plan, &[], &reader, &|| true).unwrap();
    assert!(!copy.expectations.name_guard().allows_name("orchid94z.pdf"));
    assert!(!copy.expectations.name_guard().allows_name("ORCHID94.pdf"));
}
