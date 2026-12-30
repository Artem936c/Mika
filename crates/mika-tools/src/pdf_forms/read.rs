use super::*;

fn item<T>(result: lopdf::Result<T>) -> Result<T> {
    result.map_err(|_| Error::PdfForm)
}
fn value<'a>(doc: &'a Document, dict: &'a Dictionary, key: &[u8]) -> Result<Option<&'a Object>> {
    if dict.has(key) {
        Ok(Some(item(dict.get_deref(key, doc))?))
    } else {
        Ok(None)
    }
}
fn number(v: Option<&Object>) -> Result<i64> {
    match v {
        None => Ok(0),
        Some(n) => item(n.as_i64()).and_then(|n| {
            if n >= 0 && n <= u32::MAX as i64 {
                Ok(n)
            } else {
                Err(Error::PdfForm)
            }
        }),
    }
}
fn string(v: &Object) -> Result<String> {
    if item(v.as_str())?.len() > 4096 {
        return Err(Error::PdfLimit);
    }
    let text = item(decode_text_string(v))?;
    plain(&text, 512).then_some(text).ok_or(Error::PdfForm)
}
fn name(bytes: &[u8]) -> Result<String> {
    let s = std::str::from_utf8(bytes).map_err(|_| Error::PdfForm)?;
    (!s.is_empty() && plain(s, 128))
        .then(|| s.into())
        .ok_or(Error::PdfForm)
}
fn options(doc: &Document, raw: Option<&Object>) -> Result<Vec<OptionValue>> {
    let values = item(raw.ok_or(Error::PdfForm)?.as_array())?;
    if values.is_empty() || values.len() > 256 {
        return Err(Error::PdfForm);
    }
    let mut out = vec![];
    for obj in values {
        let (_, obj) = item(doc.dereference(obj))?;
        let (value, label) = match obj {
            Object::Array(v) if v.len() == 2 => (string(&v[0])?, string(&v[1])?),
            _ => {
                let s = string(obj)?;
                (s.clone(), s)
            }
        };
        if value.is_empty()
            || label.trim().is_empty()
            || out
                .iter()
                .any(|o: &OptionValue| o.value == value || o.label == label)
        {
            return Err(Error::PdfForm);
        }
        out.push(OptionValue { value, label });
    }
    Ok(out)
}

fn kind(name: &[u8], flags: i64) -> Result<Kind> {
    // No password, multi-line, rich text, comb, file picker, action button,
    // editable combo, or multiple-selection controls in this editor.
    match name {
        b"Tx" if flags & (4096 | 8192 | 1 << 20 | 1 << 24 | 1 << 25) == 0 => Ok(Kind::Text),
        b"Btn" if flags & (1 << 16) == 0 => Ok(if flags & (1 << 15) == 0 {
            Kind::Check
        } else {
            Kind::Radio
        }),
        b"Ch" if flags & (1 << 18 | 1 << 21) == 0 => Ok(Kind::Choice),
        _ => Err(Error::PdfForm),
    }
}

pub(crate) fn read(pdf: &Pdf, sheets: &[Sheet], limit: usize) -> Result<Vec<Field>> {
    fields(pdf, sheets, limit, false)
}

// Flattening discards every annotation. Only widgets supply candidate values.
// Assembly, in contrast, must account for every annotation it would lose.
pub(crate) fn for_removal(pdf: &Pdf, sheets: &[Sheet]) -> Result<Vec<Field>> {
    fields(pdf, sheets, 256, true)
}
fn fields(pdf: &Pdf, sheets: &[Sheet], limit: usize, flatten: bool) -> Result<Vec<Field>> {
    let doc = &pdf.doc;
    let mut reader = Collector {
        pdf,
        sheets,
        limit,
        remaining: BTreeMap::new(),
        inventory: Inventory::default(),
        seen: BTreeSet::new(),
        fields: vec![],
    };
    for (i, id) in pdf.ids.iter().enumerate() {
        let Some(annots) = value(doc, item(doc.get_dictionary(*id))?, b"Annots")? else {
            continue;
        };
        let entries = item(annots.as_array())?;
        if entries.len() > 512 {
            return Err(Error::PdfLimit);
        }
        for annot in entries {
            let id = item(annot.as_reference())?;
            if flatten
                && item(
                    doc.get_dictionary(id)
                        .and_then(|d| d.get(b"Subtype"))
                        .and_then(Object::as_name),
                )? != b"Widget"
            {
                continue;
            }
            if reader.remaining.insert(id, i).is_some() {
                return Err(Error::PdfForm);
            }
            if reader.remaining.len() > 512 {
                return Err(Error::PdfLimit);
            }
        }
    }
    if let Some(form) = value(doc, item(doc.catalog())?, b"AcroForm")? {
        let fields = item(
            form.as_dict()
                .and_then(|o| o.get_deref(b"Fields", doc))
                .and_then(Object::as_array),
        )?;
        for root in fields {
            reader.collect(item(root.as_reference())?, None, vec![], vec![])?;
        }
    }
    if !reader.remaining.is_empty() {
        return Err(Error::PdfForm);
    }
    Ok(reader.fields)
}

struct Collector<'a> {
    pdf: &'a Pdf,
    sheets: &'a [Sheet],
    limit: usize,
    remaining: BTreeMap<ObjectId, usize>,
    seen: BTreeSet<ObjectId>,
    fields: Vec<Field>,
    inventory: Inventory,
}
impl<'a> Collector<'a> {
    fn collect(
        &mut self,
        id: ObjectId,
        parent: Option<ObjectId>,
        mut path: Vec<String>,
        mut parents: Vec<&'a Dictionary>,
    ) -> Result<()> {
        if path.len() >= 16 || self.seen.len() >= 1024 || self.fields.len() >= self.limit {
            return Err(Error::PdfLimit);
        }
        if !self.seen.insert(id) {
            return Err(Error::PdfForm);
        }
        let doc = &self.pdf.doc;
        let d = item(doc.get_dictionary(id))?;
        if item(d.get(b"Parent").ok().map(Object::as_reference).transpose())? != parent {
            return Err(Error::PdfForm);
        }
        let label = string(item(d.get_deref(b"T", doc))?)?;
        if label.trim().is_empty() || label.contains('.') {
            return Err(Error::PdfForm);
        }
        path.push(label);
        parents.push(d);
        let mut kids = vec![];
        if let Some(children) = value(doc, d, b"Kids")? {
            for child in item(children.as_array())? {
                let kid = item(child.as_reference())?;
                let dict = item(doc.get_dictionary(kid))?;
                if item(dict.get(b"Parent").and_then(Object::as_reference))? != id {
                    return Err(Error::PdfForm);
                }
                kids.push((kid, dict.has(b"T")));
                if kids.len() > 512 {
                    return Err(Error::PdfLimit);
                }
            }
            if kids.is_empty() || d.has(b"Subtype") {
                return Err(Error::PdfForm);
            }
            if kids.iter().all(|(_, named)| *named) {
                for (kid, _) in kids {
                    self.collect(kid, Some(id), path.clone(), parents.clone())?;
                }
                return Ok(());
            }
            if kids.iter().any(|(_, named)| *named) {
                return Err(Error::PdfForm);
            }
        } else {
            kids.push((id, false));
        }
        let inherit = |key: &[u8]| match parents.iter().rev().find(|p| p.has(key)) {
            Some(dict) => value(doc, dict, key),
            None => Ok(None),
        };
        let flags = number(inherit(b"Ff")?)?;
        let kind = kind(
            item(inherit(b"FT")?.ok_or(Error::PdfForm)?.as_name())?,
            flags,
        )?;
        let max = number(inherit(b"MaxLen")?)? as usize;
        let mut field = Field {
            name: path.join("."),
            path,
            flags,
            kind,
            required: flags & 2 != 0,
            readonly: flags & 1 != 0,
            limit: if max == 0 { 512 } else { max.min(512) },
            value: match inherit(b"V")? {
                None if kind.button() => "Off".into(),
                None => String::new(),
                Some(obj) if kind.button() => name(item(obj.as_name())?)?,
                Some(Object::Array(vals)) if kind == Kind::Choice && vals.len() == 1 => {
                    string(&vals[0])?
                }
                Some(obj) => string(obj)?,
            },
            options: if kind == Kind::Choice {
                options(doc, inherit(b"Opt")?)?
            } else {
                vec![]
            },
            widgets: vec![],
        };
        if field.name.len() > 512 {
            return Err(Error::PdfLimit);
        }
        for (kid, _) in kids {
            let widget = self.widget(kid, &field)?;
            if kind.button() {
                let state = widget.state.clone();
                if field.options.iter().any(|o| o.value == state) {
                    if kind == Kind::Radio {
                        return Err(Error::PdfForm);
                    }
                } else {
                    field.options.push(OptionValue {
                        label: state.clone(),
                        value: state,
                    });
                }
            }
            field.widgets.push(widget);
        }
        if !field.valid_value() || kind == Kind::Check && field.options.len() != 1 {
            return Err(Error::PdfForm);
        }
        self.inventory.include(&field)?;
        self.fields.push(field);
        Ok(())
    }

    fn widget(&mut self, id: ObjectId, field: &Field) -> Result<Widget> {
        let index = self.remaining.remove(&id).ok_or(Error::PdfForm)?;
        let doc = &self.pdf.doc;
        let widget = item(doc.get_dictionary(id))?;
        if item(widget.get(b"Subtype").and_then(Object::as_name))? != b"Widget"
            || number(value(doc, widget, b"F")?)? & (1 | 2 | 32 | 128 | 512) != 0
        {
            return Err(Error::PdfForm);
        }
        if let Ok(page) = widget.get(b"P") {
            if item(page.as_reference())? != self.pdf.ids[index] {
                return Err(Error::PdfForm);
            }
        }
        if let Some(mk) = value(doc, widget, b"MK")? {
            if number(value(doc, item(mk.as_dict())?, b"R")?)? != 0 {
                return Err(Error::PdfForm);
            }
        }
        let rect = Bounds::parse(doc, item(widget.get_deref(b"Rect", doc))?)?;
        let sheet = self.sheets[index];
        if !sheet.crop.contains(rect) {
            return Err(Error::PdfOverflow);
        }
        let mut state = String::new();
        if field.kind.button() {
            let ap = item(widget.get_deref(b"AP", doc).and_then(Object::as_dict))?;
            let normal = item(ap.get_deref(b"N", doc).and_then(Object::as_dict))?;
            if normal.len() != 2 || !normal.has(b"Off") {
                return Err(Error::PdfForm);
            }
            for (key, obj) in normal.iter() {
                item(doc.dereference(obj).and_then(|(_, v)| v.as_stream()))?;
                if key.as_slice() != b"Off" {
                    state = name(key)?;
                }
            }
            if let Some(appearance) = value(doc, widget, b"AS")? {
                let expected = if field.value == state {
                    state.as_str()
                } else {
                    "Off"
                };
                if name(item(appearance.as_name())?)? != expected {
                    return Err(Error::PdfForm);
                }
            }
        }
        Ok(Widget {
            id,
            page: index as u32 + 1,
            rect,
            area: sheet.view(rect),
            state,
        })
    }
}
