//! Widget appearance streams contain drawn glyphs or button marks. The
//! associated /V and /AS entries are written separately in the field tree.
use super::*;
use crate::report_pdf::Typeface;
use lopdf::{
    content::{Content, Operation},
    dictionary, Stream, StringFormat,
};

pub(crate) struct Ink {
    face: Typeface,
    pub id: ObjectId,
}
impl Ink {
    pub fn install<'a>(doc: &mut Document, strings: impl Iterator<Item = &'a str>) -> Result<Self> {
        let mut face = Typeface::new(false).map_err(|_| Error::PdfValue)?;
        // Keep ordinary typed Latin and Cyrillic input available to a viewer
        // that reuses the form's font when the recipient edits a field.
        let letters = (32u8..=126)
            .map(char::from)
            .chain('А'..='я')
            .chain(['Ё', 'ё'])
            .collect::<String>();
        face.encode(&letters).map_err(|_| Error::PdfValue)?;
        for value in strings {
            face.encode(value).map_err(|_| Error::PdfValue)?;
        }
        let id = face.install(doc);
        Ok(Self { face, id })
    }
    pub fn label(&mut self, w: f64, h: f64, size: f64, text: &str, border: bool) -> Result<Stream> {
        let width = self.face.width(text, size).map_err(|_| Error::PdfValue)?;
        if width > w - 6. || h < size * 1.30 + 2. || size < 6. {
            return Err(Error::PdfOverflow);
        }
        let mut bytes = if border { outline(w, h) } else { vec![] };
        if !text.is_empty() {
            let glyphs = self.face.encode(text).map_err(|_| Error::PdfValue)?;
            let baseline = (h - size * 0.72) / 2.;
            let text = Content {
                operations: vec![
                    Operation::new("q", vec![]),
                    Operation::new("g", vec![0.into()]),
                    Operation::new("BT", vec![]),
                    Operation::new("Tf", vec!["Mika".into(), size.into()]),
                    Operation::new(
                        "Tm",
                        vec![
                            1.into(),
                            0.into(),
                            0.into(),
                            1.into(),
                            3.into(),
                            baseline.into(),
                        ],
                    ),
                    Operation::new(
                        "Tj",
                        vec![Object::String(glyphs, StringFormat::Hexadecimal)],
                    ),
                    Operation::new("ET", vec![]),
                    Operation::new("Q", vec![]),
                ],
            }
            .encode()
            .map_err(|_| Error::Write)?;
            bytes.extend(text);
        }
        Ok(form(
            w,
            h,
            dictionary! {"Font"=>dictionary!{"Mika"=>self.id}},
            bytes,
        ))
    }
}

fn form(w: f64, h: f64, resources: Dictionary, bytes: Vec<u8>) -> Stream {
    Stream::new(
        dictionary! {
            "Type"=>"XObject", "Subtype"=>"Form", "FormType"=>1,
            "BBox"=>vec![0.into(),0.into(),w.into(),h.into()], "Resources"=>resources
        },
        bytes,
    )
}
fn outline(w: f64, h: f64) -> Vec<u8> {
    format!(
        "q 1 g 0 0 {w:.4} {h:.4} re f 0.42 G 0.7 w 0.5 0.5 {:.4} {:.4} re S Q\n",
        w - 1.,
        h - 1.
    )
    .into_bytes()
}
pub(super) fn button(w: f64, h: f64, kind: Kind, on: bool) -> Result<Stream> {
    let side = w.min(h);
    if side < 6. {
        return Err(Error::PdfOverflow);
    }
    let mut bytes = if kind == Kind::Check {
        outline(w, h)
    } else {
        vec![]
    };
    let x = (w - side) / 2.;
    let y = (h - side) / 2.;
    let mut data = format!("q {side:.4} 0 0 {side:.4} {x:.4} {y:.4} cm 0 G 0 g ");
    match (kind, on) {
        (Kind::Check, true) => {
            data.push_str("0.105 w 1 J 1 j 0.18 0.50 m 0.39 0.25 l 0.82 0.79 l S ")
        }
        (Kind::Radio, _) => {
            const CIRCLE:&str="0.5 0.06 m 0.743 0.06 0.94 0.257 0.94 0.5 c 0.94 0.743 0.743 0.94 0.5 0.94 c 0.257 0.94 0.06 0.743 0.06 0.5 c 0.06 0.257 0.257 0.06 0.5 0.06 c h ";
            data.push_str("0.05 w 1 g ");
            data.push_str(CIRCLE);
            data.push_str("B ");
            if on {
                data.push_str("0 g 0.52 0 0 0.52 0.24 0.24 cm ");
                data.push_str(CIRCLE);
                data.push_str("f ");
            }
        }
        _ => (),
    }
    data.push('Q');
    bytes.extend(data.as_bytes());
    Ok(form(w, h, dictionary! {}, bytes))
}

pub(crate) fn verify_appearances(pdf: &Pdf, fields: &[Field]) -> bool {
    if fields.is_empty() {
        return true;
    }
    let doc = &pdf.doc;
    let flag = doc
        .catalog()
        .and_then(|d| d.get_deref(b"AcroForm", doc))
        .and_then(Object::as_dict)
        .and_then(|d| d.get(b"NeedAppearances"))
        .and_then(Object::as_bool);
    matches!(flag, Ok(false))
        && fields.iter().all(|field| {
            field
                .widgets
                .iter()
                .all(|widget| visible(pdf, field, widget) == Some(true))
        })
}

fn visible(pdf: &Pdf, field: &Field, widget: &Widget) -> Option<bool> {
    let doc = &pdf.doc;
    let d = doc.get_dictionary(widget.id).ok()?;
    let normal = d
        .get_deref(b"AP", doc)
        .ok()?
        .as_dict()
        .ok()?
        .get_deref(b"N", doc)
        .ok()?;
    let selected = field.value == widget.state;
    let stream = if field.kind.button() {
        let state = d.get(b"AS").ok()?.as_name().ok()?;
        let expected = if selected {
            widget.state.as_bytes()
        } else {
            b"Off"
        };
        if state != expected {
            return None;
        }
        normal
            .as_dict()
            .ok()?
            .get_deref(state, doc)
            .ok()?
            .as_stream()
            .ok()?
    } else {
        normal.as_stream().ok()?
    };
    let bbox = Bounds::parse(doc, stream.dict.get(b"BBox").ok()?).ok()?;
    if bbox.0 != [0., 0., widget.rect.width(), widget.rect.height()] || stream.dict.has(b"Matrix") {
        return None;
    }
    if !field.kind.button() {
        let layer = pdf.form_layer(stream)?;
        return Some(!layer.image && layer.text == field.label());
    }
    // Read back the selected vector drawing independently of /V and /AS.
    let bytes = stream.decompressed_content_with_limit(8192).ok()?;
    let drawing = Content::decode(&bytes).ok()?;
    let has = |op: &str| drawing.operations.iter().any(|item| item.operator == op);
    Some(match field.kind {
        Kind::Check => has("S") && has("l") == selected,
        Kind::Radio => has("B") && has("f") == selected,
        _ => false,
    })
}
