//! Compare the converter's renderings with an independent PDF parser and,
//! where installed, the platform renderer. Never treat equal page counts
//! or a matching text layer as proof that text fits its boxes.
use super::*;
use crate::{document_import::Error, page_layout::pdf::Pdf};
use lopdf::{Dictionary, Object};
use std::collections::BTreeSet;
use Error::ImportCheck as BAD;

fn safe_dict(dict: &Dictionary, depth: u8) -> bool {
    dict.iter().all(|(key, obj)| {
        match key.as_slice() {
            b"OpenAction" if obj.as_array().is_ok() => {}
            b"OpenAction" | b"AA" | b"JavaScript" | b"JS" | b"Launch" | b"RichMedia"
            | b"EmbeddedFiles" | b"EF" | b"URI" | b"AcroForm" | b"XFA" | b"Filespec"
            | b"SubmitForm" | b"GoToR" | b"Annots" => return false,
            b"S" if obj.as_name().is_ok_and(|name| {
                matches!(
                    name,
                    b"Launch"
                        | b"URI"
                        | b"JavaScript"
                        | b"GoToR"
                        | b"GoToE"
                        | b"SubmitForm"
                        | b"ImportData"
                        | b"Rendition"
                        | b"Sound"
                        | b"Movie"
                )
            }) =>
            {
                return false
            }
            b"Type"
                if obj
                    .as_name()
                    .is_ok_and(|name| matches!(name, b"EmbeddedFile" | b"Filespec" | b"Sig")) =>
            {
                return false
            }
            _ => {}
        }
        safe(obj, depth + 1)
    })
}
fn safe(obj: &Object, depth: u8) -> bool {
    if depth >= 32 {
        return false;
    }
    match obj {
        Object::Dictionary(d) => safe_dict(d, depth),
        Object::Stream(s) => safe_dict(&s.dict, depth),
        Object::Array(v) => v.iter().all(|item| safe(item, depth + 1)),
        _ => true,
    }
}
fn font_names(pdf: &Pdf) -> Option<Vec<BTreeSet<String>>> {
    let mut pages = Vec::new();
    let mut left = 4096usize;
    for id in &pdf.ids {
        let mut names = BTreeSet::new();
        for font in pdf.doc.get_page_fonts(*id).ok()?.into_values() {
            left = left.checked_sub(1)?;
            let raw = font.get(b"BaseFont").ok()?.as_name().ok()?;
            if raw.len() > 256 {
                return None;
            }
            let name = std::str::from_utf8(raw).ok()?;
            let clean = name
                .split_once('+')
                .filter(|(pre, _)| pre.len() == 6 && pre.bytes().all(|b| b.is_ascii_uppercase()))
                .map_or(name, |(_, base)| base);
            names.insert(clean.to_owned());
        }
        pages.push(names)
    }
    pages.iter().any(|p| !p.is_empty()).then_some(pages)
}
#[derive(Debug)]
pub(crate) struct Rendered {
    count: usize,
    text: Option<String>,
    fonts: Option<Vec<BTreeSet<String>>>,
}
fn compact(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}
impl Rendered {
    pub(crate) fn read(bytes: &[u8]) -> Result<Self, Error> {
        let pdf = Pdf::open(bytes).map_err(|_| BAD)?;
        if pdf.signed || !pdf.doc.objects.values().all(|o| safe(o, 0)) {
            return Err(BAD);
        }
        if pdf.ids.len() > 32 {
            return Err(Error::ImportLimit);
        }
        let fonts = font_names(&pdf);
        let text = (0..pdf.ids.len())
            .try_fold(String::new(), |mut body, i| {
                body.push_str(&compact(&pdf.layer(i)?.text));
                (body.len() <= 2_000_000).then_some(body)
            })
            .filter(|s| !s.is_empty());
        Ok(Self {
            count: pdf.ids.len(),
            fonts,
            text,
        })
    }
    pub(crate) fn compare(&self, b: &Rendered) -> Vec<Check> {
        use Aspect::*;
        let mut checks = vec![Check::counts(Pages, Some(self.count), Some(b.count))];
        let count = |v: &Vec<BTreeSet<String>>| v.iter().flatten().collect::<BTreeSet<_>>().len();
        checks.push(match (&self.fonts, &b.fonts) {
            (Some(left), Some(right)) => {
                let mut check = Check::compared(Fonts, count(left), count(right), left == right);
                if let Some((page, (a, b))) = left
                    .iter()
                    .zip(right)
                    .enumerate()
                    .find(|(_, (a, b))| a != b)
                {
                    check.at = Some((page + 1).to_string());
                    let first = |a: &BTreeSet<String>, b: &BTreeSet<String>| {
                        a.difference(b)
                            .find(|name| {
                                name.len() <= 64
                                    && name
                                        .chars()
                                        .all(|c| c.is_alphanumeric() || " -_.".contains(c))
                            })
                            .cloned()
                            .unwrap_or_default()
                    };
                    check.sample = Some([first(a, b), first(b, a)]);
                }
                check
            }
            _ => Check::unknown(Fonts),
        });
        checks.push(match (&self.text, &b.text) {
            (Some(left), Some(right)) => Check::compared(
                Readback,
                left.chars().count(),
                right.chars().count(),
                left == right,
            ),
            _ => Check::unknown(Readback),
        });
        checks
    }
    pub(crate) fn flattened(&self, original: &Pages) -> Vec<Check> {
        use Aspect::*;
        let text = compact(&original.text.concat());
        let mut checks = vec![
            match &self.text {
                Some(body) => Check::compared(
                    Text,
                    text.chars().count(),
                    body.chars().count(),
                    text == *body,
                ),
                None => Check::unknown(Text),
            },
            Check::counts(Pages, original.page_hint, Some(self.count)),
            Check::counts(Tables, original.tables, None),
            Check::counts(Pictures, original.pictures, None),
            Check::unknown(Fonts),
            Check::unknown(Order),
            Check {
                status: State::Different,
                ..Check::unknown(Styles)
            },
        ];
        if let Some(slides) = original.slides {
            checks.push(Check::counts(Slides, Some(slides), Some(self.count)));
        } else {
            checks.push(Check::counts(Footnotes, original.footnotes, None));
        }
        checks
    }
}
#[cfg(windows)]
struct Frame {
    digest: [u8; 32],
    thumb: String,
    edge: bool,
}
#[cfg(windows)]
fn frames(bytes: &[u8], live: impl Fn() -> bool + Send + 'static) -> Option<Vec<Frame>> {
    use sha2::{Digest, Sha256};
    crate::page_layout::with_reader(bytes.to_vec(), true, move |reader, pdf| {
        use crate::papers::Error::Unreadable;
        let count = reader.count() as usize;
        if count > 32 || count != pdf.ok_or(Unreadable)?.ids.len() {
            return Err(Unreadable);
        }
        (0..count)
            .map(|index| {
                if !live() {
                    return Err(crate::papers::Error::Stopped);
                }
                let frame = reader.render(index).map_err(|_| Unreadable)?;
                let mut hash = Sha256::new();
                hash.update(frame.w.to_le_bytes());
                hash.update(frame.h.to_le_bytes());
                hash.update(&frame.rgb);
                let edge = frame
                    .rgb
                    .chunks_exact((frame.w * 3) as usize)
                    .enumerate()
                    .any(|(row, data)| {
                        let dark = |p: &[u8]| p.iter().any(|n| *n < 224);
                        if row == 0 || row + 1 == frame.h as usize {
                            dark(data)
                        } else {
                            dark(&data[..3]) || dark(&data[data.len() - 3..])
                        }
                    });
                Ok(Frame {
                    digest: hash.finalize().into(),
                    thumb: frame.fit(300).png().map_err(|_| Unreadable)?,
                    edge,
                })
            })
            .collect()
    })
    .ok()
}
/// Only one pair of thumbnails leaves the verifier. A new mark touching
/// the edge is a reason to inspect the result. It cannot prove overflow.
pub(crate) fn visuals(
    _before: Option<&[u8]>,
    _after: &[u8],
    checks: &mut Vec<Check>,
    _live: impl Fn() -> bool + Clone + Send + 'static,
) -> Option<Preview> {
    #[cfg(windows)]
    if let Some(right) = frames(_after, _live.clone()) {
        if let Some(left) = _before.and_then(|bytes| frames(bytes, _live.clone())) {
            let first = left
                .iter()
                .zip(&right)
                .position(|(a, b)| a.digest != b.digest);
            let mut layout =
                Check::compared(Aspect::Layout, left.len(), right.len(), first.is_none());
            layout.at = first.map(|index| (index + 1).to_string());
            checks.push(layout);
            let edge = left.iter().zip(&right).position(|(a, b)| b.edge && !a.edge);
            let mut risk = Check::unknown(Aspect::Overflow);
            risk.at = edge.map(|index| (index + 1).to_string());
            checks.push(risk);
            let page = first.unwrap_or(0);
            return Some(Preview {
                page: page + 1,
                original: left.get(page)?.thumb.clone(),
                copy: right.get(page)?.thumb.clone(),
            });
        }
    }
    checks.push(Check::unknown(Aspect::Layout));
    checks.push(Check::unknown(Aspect::Overflow));
    None
}
