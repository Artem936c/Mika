//! Copy reachable resources for the selected pages only. Reusing the source
//! catalog would retain unselected pages, old field values and actions.
use super::*;
use crate::pdf_forms::Ink;
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream};
use std::io::Write;

pub(super) struct Built {
    pub doc: Document,
    pub ids: Vec<ObjectId>,
}

struct Builder {
    doc: Document,
    ids: BTreeMap<(usize, ObjectId), ObjectId>,
    active: BTreeSet<(usize, ObjectId)>,
    bytes: usize,
    nodes: usize,
}

impl Builder {
    fn spend(&mut self, n: usize) -> Result<()> {
        self.bytes = self.bytes.checked_sub(n).ok_or(Error::PdfLimit)?;
        Ok(())
    }
    fn copy(&mut self, source: &Source, obj: &Object, depth: usize) -> Result<Object> {
        if depth > 64 || self.doc.max_id > 80_000 {
            return Err(Error::PdfLimit);
        }
        self.nodes = self.nodes.checked_sub(1).ok_or(Error::PdfLimit)?;
        match obj {
            Object::Reference(id) => {
                let key = (source.file, *id);
                if let Some(mapped) = self.ids.get(&key) {
                    return Ok(Object::Reference(*mapped));
                }
                if !self.active.insert(key) {
                    return Err(Error::PdfPage);
                }
                let original = source.pdf.doc.objects.get(id).ok_or(Error::PdfPage)?;
                let data = self.copy(source, original, depth + 1)?;
                let mapped = self.doc.add_object(data);
                self.ids.insert(key, mapped);
                self.active.remove(&key);
                Ok(Object::Reference(mapped))
            }
            Object::Array(items) => {
                let items = items
                    .iter()
                    .map(|item| self.copy(source, item, depth + 1))
                    .collect::<Result<Vec<_>>>()?;
                Ok(Object::Array(items))
            }
            Object::Dictionary(d) => Ok(Object::Dictionary(
                self.dictionary(source, d, depth, false)?,
            )),
            Object::Stream(s) => {
                self.spend(s.content.len())?;
                let d = self.dictionary(source, &s.dict, depth, true)?;
                Ok(Object::Stream(Stream::new(d, s.content.clone())))
            }
            Object::String(bytes, _) | Object::Name(bytes) => {
                self.spend(bytes.len())?;
                Ok(obj.clone())
            }
            _ => Ok(obj.clone()),
        }
    }
    fn dictionary(
        &mut self,
        source: &Source,
        d: &Dictionary,
        depth: usize,
        stream: bool,
    ) -> Result<Dictionary> {
        if matches!(
            d.get(b"Type").and_then(Object::as_name).ok(),
            Some(
                b"Page"
                    | b"Pages"
                    | b"Catalog"
                    | b"Annot"
                    | b"Action"
                    | b"Filespec"
                    | b"ObjStm"
                    | b"XRef"
            )
        ) {
            return Err(Error::PdfActive);
        }
        let mut target = Dictionary::new();
        for (key, value) in d.iter() {
            if stream && key == b"Length"
                || matches!(
                    key.as_slice(),
                    b"Metadata" | b"PieceInfo" | b"StructParent" | b"StructParents"
                )
            {
                continue;
            }
            self.spend(key.len())?;
            target.set(key.clone(), self.copy(source, value, depth + 1)?);
        }
        Ok(target)
    }
    fn page(
        &mut self,
        page: &Page<'_>,
        tree: ObjectId,
        mut ink: Option<&mut Ink>,
    ) -> Result<Dictionary> {
        let source = page.source;
        let id = source.pdf.ids[page.index];
        let original = &source.pdf.doc;
        let mut target = dictionary! {"Type"=>"Page","Parent"=>tree};
        page.sheet.put(&mut target);
        let dict = original.get_dictionary(id).map_err(|_| Error::PdfPage)?;
        for key in [b"Group".as_slice(), b"BleedBox", b"TrimBox", b"ArtBox"] {
            if let Ok(v) = dict.get(key) {
                target.set(key, self.copy(source, v, 0)?);
            }
        }
        let mut resources = match sheet::inherited(original, id, b"Resources")? {
            Some(resources) => self.dictionary(
                source,
                resources.as_dict().map_err(|_| Error::PdfPage)?,
                0,
                false,
            )?,
            None => Dictionary::new(),
        };
        let mut bytes = source.pdf.contents(page.index).ok_or(Error::PdfPage)?;
        self.spend(bytes.len())?;
        if !page.overlays.is_empty() {
            // Keep a page's scale, clip and transforms away from new text.
            if source.pdf.layer(page.index).is_none() {
                return Err(Error::PdfPage);
            }
            let mut content = Vec::with_capacity(bytes.len() + 512);
            content.extend(b"q\n");
            content.append(&mut bytes);
            content.extend(b"\nQ\n");
            let mut objects = if resources.has(b"XObject") {
                resources
                    .get_deref(b"XObject", &self.doc)
                    .and_then(Object::as_dict)
                    .map_err(|_| Error::PdfPage)?
                    .clone()
            } else {
                Dictionary::new()
            };
            for (number, overlay) in page.overlays.iter().enumerate() {
                let (matrix, w, h) = page.sheet.position(overlay.area)?;
                let stream = ink.as_deref_mut().ok_or(Error::Write)?.label(
                    w,
                    h,
                    f64::from(overlay.size),
                    &overlay.value,
                    false,
                )?;
                let name = format!("MikaOverlay{number}");
                if objects.has(name.as_bytes()) {
                    return Err(Error::PdfCollision);
                }
                objects.set(name.as_bytes(), self.doc.add_object(stream));
                let [a, b, c, d, e, f] = matrix;
                writeln!(content, "q {a} {b} {c} {d} {e:.4} {f:.4} cm /{name} Do Q")
                    .map_err(|_| Error::Write)?;
            }
            resources.set("XObject", objects);
            bytes = content;
        }
        target.set("Resources", resources);
        target.set(
            "Contents",
            self.doc.add_object(Stream::new(dictionary! {}, bytes)),
        );
        Ok(target)
    }
}

pub(super) fn build(job: &Job<'_>) -> Result<Built> {
    let mut b = Builder {
        doc: Document::with_version("1.7"),
        ids: BTreeMap::new(),
        active: BTreeSet::new(),
        bytes: MAX_BYTES,
        nodes: 400_000,
    };
    let tree = b.doc.new_object_id();
    let mut root = dictionary! {"Type"=>"Catalog","Pages"=>tree};
    let mut ink = if !job.fields.is_empty() || job.pages.iter().any(|p| !p.overlays.is_empty()) {
        let strings = job
            .fields
            .iter()
            .filter(|f| !f.kind.button())
            .map(Field::label)
            .chain(
                job.pages
                    .iter()
                    .flat_map(|p| p.overlays.iter().map(|o| o.value.as_str())),
            );
        Some(Ink::install(&mut b.doc, strings)?)
    } else {
        None
    };
    let mut ids = vec![];
    for page in &job.pages {
        let d = b.page(page, tree, ink.as_mut())?;
        ids.push(b.doc.add_object(d));
    }
    if !job.fields.is_empty() {
        let form = pdf_forms::write(
            &mut b.doc,
            ink.as_mut().ok_or(Error::Write)?,
            &job.fields,
            &ids,
        )?;
        root.set("AcroForm", form);
    }
    let kids = ids
        .iter()
        .copied()
        .map(Object::Reference)
        .collect::<Vec<_>>();
    b.doc.set_object(
        tree,
        dictionary! {"Type"=>"Pages","Count"=>ids.len() as i64,"Kids"=>kids},
    );
    let root = b.doc.add_object(root);
    b.doc.trailer.set("Root", root);
    Ok(Built { doc: b.doc, ids })
}
