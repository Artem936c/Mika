use super::*;
use crate::{pdf_forms, table_ocr};

fn expand(r: Rect, w: u32, h: u32, amount: u32) -> Rect {
    let x = r.x.saturating_sub(amount);
    let y = r.y.saturating_sub(amount);
    Rect {
        x,
        y,
        w: (r.x + r.w + amount).min(w) - x,
        h: (r.y + r.h + amount).min(h) - y,
    }
}

/// Manual rectangles use the displayed page, independent of preview scale.
/// Round outwards so the final pixel at a fractional edge is also removed.
pub(super) fn area([x, y, w, h]: [u16; 4], width: u32, height: u32) -> Result<Rect, Error> {
    let [x, y, w, h] = [x, y, w, h].map(u32::from);
    if w == 0 || h == 0 || x + w > 1000 || y + h > 1000 {
        return Err(Error::RedactSelection);
    }
    let left = x * width / 1000;
    let top = y * height / 1000;
    Ok(Rect {
        x: left,
        y: top,
        w: ((x + w) * width).div_ceil(1000) - left,
        h: ((y + h) * height).div_ceil(1000) - top,
    })
}

fn contact_label(s: &str) -> bool {
    matches!(
        s,
        "contact"
            | "контакт"
            | "email"
            | "phone"
            | "mail"
            | "телефон"
            | "тел"
            | "почта"
            | "address"
            | "адрес"
    )
}
fn keep_label(s: &str) -> bool {
    matches!(
        s,
        "revenue" | "code" | "номер" | "код" | "документ" | "выручка" | "сумма" | "amount"
    )
}
fn suggest(
    hints: &mut Vec<Hint>,
    page: u32,
    kind: Kind,
    field: Option<&str>,
    value: &str,
    retain: bool,
) {
    if hints.len() >= 96
        || value.len() > 256
        || value.trim().is_empty()
        || !pdf_forms::plain(value, 256)
        || hints
            .iter()
            .any(|h| h.page == page && h.field.as_deref() == field && h.value == value)
    {
        return;
    }
    hints.push(Hint {
        page,
        kind,
        field: field.map(str::to_owned),
        value: value.into(),
        retain,
    })
}

struct Budget {
    text: usize,
    tokens: usize,
}
impl Budget {
    fn spend(&mut self, text: &str, words: usize) -> Result<(), Error> {
        self.text = self
            .text
            .checked_sub(text.len())
            .ok_or(Error::RedactLimit)?;
        self.tokens = self.tokens.checked_sub(words).ok_or(Error::RedactLimit)?;
        Ok(())
    }
}
pub(crate) fn inspect(
    pdf: &Pdf,
    reader: &dyn Reader,
    live: &dyn Fn() -> bool,
) -> Result<Inspection, Error> {
    active(live)?;
    check_for_removal(pdf)?;
    if reader.count() as usize != pdf.ids.len() || !(1..=60).contains(&reader.count()) {
        return Err(Error::RedactLimit);
    }
    let languages = reader.installed();
    if languages.is_empty() {
        return Err(Error::RedactOcr);
    }
    let sheets = pdf
        .ids
        .iter()
        .map(|id| Sheet::read(&pdf.doc, *id))
        .collect::<Result<Vec<_>, _>>()?;
    let fields = pdf_forms::for_removal(pdf, &sheets)?;
    let mut hints = vec![];
    let mut pages = vec![];
    let mut budget = Budget {
        text: 1_000_000,
        tokens: 24_000,
    };
    for (index, sheet) in sheets.iter().enumerate() {
        active(live)?;
        let number = index as u32 + 1;
        let layer = pdf.layer(index).ok_or(Error::RedactBlocked)?;
        budget.spend(&layer.text, 0)?;
        let frame = reader.render(index).map_err(|_| Error::Unreadable)?;
        let points = sheet.size();
        let scale = f64::from(frame.w.max(frame.h)) / points.0.max(points.1);
        if (f64::from(frame.w) - points.0 * scale).abs() > 2.
            || (f64::from(frame.h) - points.1 * scale).abs() > 2.
        {
            return Err(Error::RedactBlocked);
        }
        let reading = page_layout::recognize(reader, &frame, &languages, None, live);
        active(live)?;
        let reading = reading.map_err(|_| Error::RedactOcr)?;
        let mut page = SourcePage {
            points,
            width: frame.w,
            height: frame.h,
            turn: reading.turn,
            language: reading.language,
            original: Sha256::digest(&frame.rgb).into(),
            text: key(&layer.text, true),
            image: layer.image || layer.text.trim().is_empty(),
            words: vec![],
            fields: vec![],
        };
        for field in &fields {
            if field.kind.button() || field.value.is_empty() {
                continue;
            }
            for widget in field.widgets.iter().filter(|w| w.page == number) {
                let region = expand(area(widget.area, frame.w, frame.h)?, frame.w, frame.h, 3);
                for term in [field.value.as_str(), field.label()] {
                    budget.spend(term, 1)?;
                    let value = key(term, true);
                    if !value.is_empty()
                        && !page
                            .fields
                            .iter()
                            .any(|v| v.area == region && v.key == value)
                    {
                        page.fields.push(Token {
                            key: value,
                            area: region,
                        })
                    }
                }
                let label = key(field.name.rsplit('.').next().unwrap_or_default(), false);
                suggest(
                    &mut hints,
                    number,
                    Kind::Field,
                    Some(&field.name),
                    field.label(),
                    keep_label(&label),
                );
            }
        }
        let (w, h) = if page.turn.is_multiple_of(180) {
            (frame.w, frame.h)
        } else {
            (frame.h, frame.w)
        };
        let mut previous = String::new();
        for word in reading.words {
            if word.text.trim().is_empty() {
                continue;
            }
            if !pdf_forms::plain(&word.text, 512) {
                return Err(Error::RedactLimit);
            }
            budget.spend(&word.text, 1)?;
            let rect = table_ocr::bounds(&word, w, h).map_err(|_| Error::RedactOcr)?;
            let original = rect.original(frame.w, frame.h, page.turn, reading.skew);
            if !original.inside(frame.w, frame.h) {
                return Err(Error::RedactOcr);
            }
            let token = key(&word.text, true);
            if token.is_empty() {
                continue;
            }
            let digits = word.text.bytes().filter(u8::is_ascii_digit).count();
            let retain = keep_label(&previous);
            if retain || contact_label(&previous) || word.text.contains('@') || digits >= 7 {
                let kind = if page.text.contains(&token) {
                    Kind::Text
                } else {
                    Kind::Image
                };
                suggest(&mut hints, number, kind, None, &word.text, retain);
            }
            previous = key(&word.text, false);
            let pad = (rect.h / 4).clamp(3, 28);
            page.words.push(Token {
                key: token,
                area: expand(original, frame.w, frame.h, pad),
            });
        }
        if page.words.is_empty() {
            return Err(Error::RedactOcr);
        }
        pages.push(page);
    }
    active(live)?;
    Ok(Inspection {
        summary: Summary {
            review: page_layout::revision(),
            pages: pages.len(),
            hints,
        },
        pages,
    })
}

fn canonical(values: &[String], private: bool) -> Result<Vec<String>, Error> {
    if values.len() > 8 {
        return Err(Error::RedactLimit);
    }
    let mut keys = vec![];
    for value in values {
        if !pdf_forms::plain(value, 256) {
            return Err(Error::RedactSelection);
        }
        let part = key(value, private);
        if part.is_empty() || keys.contains(&part) {
            return Err(Error::RedactSelection);
        }
        keys.push(part);
    }
    Ok(keys)
}

impl Locations {
    fn add(&mut self, r: Rect) -> Result<(), Error> {
        let covers = |u: Rect, v: Rect| {
            u.x <= v.x && u.y <= v.y && u.x + u.w >= v.x + v.w && u.y + u.h >= v.y + v.h
        };
        if self.areas.iter().any(|a| covers(*a, r)) {
            return Ok(());
        }
        self.areas.retain(|a| !covers(r, *a));
        if self.areas.len() >= 128 {
            return Err(Error::RedactLimit);
        }
        self.areas.push(r);
        Ok(())
    }
}

// Catch a single missing, added or substituted OCR character in a
// longer value. Only compare whole words, and flag these boxes for review.
fn close_reading(a: &str, b: &str) -> bool {
    if b.contains(a) {
        return false;
    }
    let m = a.chars().count();
    let n = b.chars().count();
    if m.abs_diff(n) > 1 {
        return false;
    }
    let mut left = a.chars().peekable();
    let mut right = b.chars().peekable();
    let mut changed = false;
    while left.peek().is_some() || right.peek().is_some() {
        if left.peek() == right.peek() {
            left.next();
            right.next();
        } else {
            if changed {
                return false;
            }
            if m >= n {
                left.next();
            }
            if n >= m {
                right.next();
            }
            changed = true;
        }
    }
    changed
}

impl SourcePage {
    fn locate(
        &self,
        keys: &[String],
        retained: &[String],
        seen: &mut [bool],
        variants: &mut Vec<String>,
    ) -> Result<Locations, Error> {
        let mut hit = Locations {
            width: self.width,
            height: self.height,
            text: false,
            image: false,
            field: false,
            uncertain: false,
            areas: vec![],
            probes: vec![],
        };
        let mut line = String::new();
        let mut ends = Vec::with_capacity(self.words.len());
        for word in &self.words {
            line.push_str(&word.key);
            ends.push(line.len());
        }
        for (n, value) in keys.iter().enumerate() {
            let in_text = self.text.contains(value);
            hit.text |= in_text;
            for field in &self.fields {
                if field.key.contains(value) {
                    hit.field = true;
                    seen[n] = true;
                    hit.add(field.area)?
                }
            }
            // A phone number or address can span punctuation, spaces and
            // line breaks. Keep separate word boxes across those breaks.
            for (start, _) in line.match_indices(value) {
                let first = ends.partition_point(|&end| end <= start);
                let last = ends.partition_point(|&end| end < start + value.len());
                for word in &self.words[first..=last] {
                    hit.add(word.area)?
                }
                hit.image |= self.image || !in_text;
                seen[n] = true;
            }
            if !(8..=64).contains(&value.chars().count()) {
                continue;
            }
            for first in 0..self.words.len() {
                let start = if first == 0 { 0 } else { ends[first - 1] };
                let lower = start + value.len().saturating_sub(4);
                let upper = start + value.len() + 4;
                let from = ends.partition_point(|&end| end < lower).max(first);
                for (last, &end) in ends
                    .iter()
                    .enumerate()
                    .skip(from)
                    .take_while(|(_, end)| **end <= upper)
                {
                    let candidate = &line[start..end];
                    if !close_reading(value, candidate) {
                        continue;
                    }
                    if !variants.iter().any(|v| v == candidate) {
                        if variants.len() >= 16 {
                            return Err(Error::RedactLimit);
                        }
                        variants.push(candidate.to_string())
                    }
                    for word in &self.words[first..=last] {
                        hit.add(word.area)?
                    }
                    hit.image = true;
                    hit.uncertain = true;
                    seen[n] = true;
                }
            }
        }
        // A full-page read can miss a small control, especially inside a
        // border. Locate possible regions now. The verifier must read the
        // expected digits exactly from the new page, with no substitutions.
        for control in retained {
            let want = key(control, true);
            if let Some(widget) = self.fields.iter().find(|t| t.key == want) {
                let r = widget.area;
                let inset = (r.h.min(r.w) / 10 + 3).min(r.w.min(r.h) / 4);
                hit.probes.push(Rect {
                    x: r.x + inset,
                    y: r.y + inset,
                    w: r.w - 2 * inset,
                    h: r.h - 2 * inset,
                });
            }
            if let Some(word) = self.words.iter().find(|t| t.key == want) {
                hit.probes.push(word.area);
            }
        }
        Ok(hit)
    }
}
impl Inspection {
    pub(crate) fn find(&self, remove: &[String], keep: &[String]) -> Result<Plan, Error> {
        let mut private = canonical(remove, true)?;
        let retained = canonical(keep, false)?;
        if private.is_empty()
            || retained
                .iter()
                .any(|s| private.iter().any(|v| key(s, true).contains(v)))
        {
            return Err(Error::RedactSelection);
        }
        let mut seen = vec![false; private.len()];
        let mut variants = vec![];
        let pages = self
            .pages
            .iter()
            .map(|page| page.locate(&private, &retained, &mut seen, &mut variants))
            .collect::<Result<Vec<_>, _>>()?;
        let missing = seen
            .iter()
            .enumerate()
            .filter_map(|(i, b)| (!b).then_some(i))
            .collect();
        let targets = private.len();
        private.extend(variants);
        Ok(Plan {
            id: page_layout::revision(),
            review: self.summary.review,
            pages,
            missing,
            targets,
            checks: Expectations::new(&private, &retained),
        })
    }
}
