//! Bound both the on-disk file and the decoded page, fonts and operations.
//! Never activate links, actions, JavaScript or a password prompt.
use crate::papers::Error;
use lopdf::{
    content::{Content, Operation},
    Dictionary, Document, LoadOptions, Object, ObjectId, Stream,
};
use std::collections::{BTreeMap, HashSet};

pub(crate) struct Pdf {
    pub doc: Document,
    pub ids: Vec<ObjectId>,
    pub signed: bool,
}
pub(crate) struct Layer {
    pub text: String,
    // Images, invisible text and optional content must be corroborated by
    // the rendering before any text is shown, even in the local review.
    pub image: bool,
}
const STREAM_LIMIT: usize = 2 * 1024 * 1024;

impl Pdf {
    pub fn open(bytes: &[u8]) -> Result<Self, Error> {
        if bytes.len() > 50 * 1024 * 1024 || !bytes.starts_with(b"%PDF-") {
            return Err(Error::Unreadable);
        }
        let doc = Document::load_mem_with_options(
            bytes,
            LoadOptions {
                strict: true,
                max_decompressed_size: Some(STREAM_LIMIT),
                ..Default::default()
            },
        )
        .map_err(|e| match e {
            lopdf::Error::InvalidPassword | lopdf::Error::Decryption(_) => Error::PdfProtected,
            _ => Error::Unreadable,
        })?;
        if doc.trailer.has(b"Encrypt") || doc.was_encrypted() {
            return Err(Error::PdfProtected);
        }
        if doc.objects.len() > 80_000 || doc.max_id > 1_000_000 {
            return Err(Error::Many);
        }
        let ids = doc.page_iter().take(4097).collect::<Vec<_>>();
        if ids.len() > 4096 {
            return Err(Error::Many);
        }
        let tree = doc
            .catalog()
            .and_then(|c| c.get(b"Pages"))
            .and_then(Object::as_reference)
            .and_then(|id| doc.get_dictionary(id))
            .map_err(|_| Error::Unreadable)?;
        let count = tree.get(b"Count").and_then(Object::as_i64).ok();
        if ids.is_empty()
            || count != Some(ids.len() as i64)
            || ids.iter().collect::<HashSet<_>>().len() != ids.len()
        {
            return Err(Error::Unreadable);
        }
        let signed = doc.objects.values().any(signature);
        Ok(Self { doc, ids, signed })
    }

    fn reader(&self) -> LayerReader<'_> {
        LayerReader {
            doc: &self.doc,
            remaining: STREAM_LIMIT,
            operations: 50_000,
            fonts: 48,
            result: Layer {
                text: String::new(),
                image: false,
            },
        }
    }
    pub(crate) fn contents(&self, index: usize) -> Option<Vec<u8>> {
        self.reader().contents(*self.ids.get(index)?)
    }
    pub(crate) fn form_layer(&self, stream: &Stream) -> Option<Layer> {
        let mut reader = self.reader();
        let bytes = reader.decode(stream)?;
        let resources = stream
            .dict
            .get_deref(b"Resources", &self.doc)
            .ok()?
            .as_dict()
            .ok()?;
        reader.read(&bytes, Some(resources), 0)?;
        let text = &mut reader.result.text;
        text.truncate(text.trim_end_matches('\n').len());
        Some(reader.result)
    }
    pub(crate) fn layer(&self, index: usize) -> Option<Layer> {
        let id = *self.ids.get(index)?;
        let mut reader = self.reader();
        let content = reader.contents(id)?;
        let (direct, inherited) = self.doc.get_page_resources(id).ok()?;
        let resources = direct.or_else(|| self.doc.get_dictionary(*inherited.first()?).ok());
        reader.read(&content, resources, 0)?;
        let text = &mut reader.result.text;
        text.truncate(text.trim_end_matches('\n').len());
        Some(reader.result)
    }
}

// Each nested form spends the same page budget as the outer content stream.
// A broken reference is an unchecked layer, even if OCR can see some words.
struct LayerReader<'a> {
    doc: &'a Document,
    remaining: usize,
    operations: usize,
    fonts: usize,
    result: Layer,
}
impl LayerReader<'_> {
    fn decode(&mut self, stream: &Stream) -> Option<Vec<u8>> {
        if stream.dict.has(b"Filter") {
            stream.filters().ok()?;
        }
        let data = stream
            .decompressed_content_with_limit(self.remaining)
            .ok()?;
        self.remaining = self.remaining.checked_sub(data.len())?;
        Some(data)
    }

    fn contents(&mut self, id: ObjectId) -> Option<Vec<u8>> {
        let page = self.doc.get_dictionary(id).ok()?;
        if !page.has(b"Contents") {
            return Some(vec![]);
        }
        match page.get_deref(b"Contents", self.doc).ok()? {
            Object::Null => Some(vec![]),
            Object::Stream(s) => self.decode(s),
            Object::Array(items) if items.len() <= 1024 => {
                let mut bytes = vec![];
                for obj in items {
                    let (_, child) = self.doc.dereference(obj).ok()?;
                    bytes.extend(self.decode(child.as_stream().ok()?)?);
                    bytes.push(b'\n');
                }
                Some(bytes)
            }
            _ => None,
        }
    }

    fn read(&mut self, content: &[u8], resources: Option<&Dictionary>, depth: usize) -> Option<()> {
        if depth > 8 {
            return None;
        }
        let mut encodings = BTreeMap::new();
        let mut current = None;
        let mut stack = vec![];
        for op in Content::<Vec<Operation>>::decode_iter(content) {
            self.operations = self.operations.checked_sub(1)?;
            let op = op.ok()?;
            let args = &op.operands;
            match op.operator.as_str() {
                "q" if stack.len() < 64 => stack.push(current.clone()),
                "q" => return None,
                "Q" => current = stack.pop()?,
                "Do" => {
                    self.result.image = true;
                    let name = args.first()?.as_name().ok()?;
                    let group = resources?
                        .get_deref(b"XObject", self.doc)
                        .ok()?
                        .as_dict()
                        .ok()?;
                    let stream = group.get_deref(name, self.doc).ok()?.as_stream().ok()?;
                    match stream.dict.get(b"Subtype").ok()?.as_name().ok()? {
                        b"Image" => (),
                        b"Form" => {
                            let inner = if stream.dict.has(b"Resources") {
                                Some(
                                    stream
                                        .dict
                                        .get_deref(b"Resources", self.doc)
                                        .ok()?
                                        .as_dict()
                                        .ok()?,
                                )
                            } else {
                                resources
                            };
                            let data = self.decode(stream)?;
                            self.read(&data, inner, depth + 1)?;
                        }
                        _ => return None,
                    }
                }
                "BI" | "BDC" | "gs" => self.result.image = true,
                "Tr" if !matches!(args.first()?, Object::Integer(0..=2)) => {
                    self.result.image = true
                }
                "Tf" => {
                    let name = args.first()?.as_name().ok()?;
                    if !encodings.contains_key(name) {
                        self.fonts = self.fonts.checked_sub(1)?;
                        let group = resources?
                            .get_deref(b"Font", self.doc)
                            .ok()?
                            .as_dict()
                            .ok()?;
                        let font = group.get_deref(name, self.doc).ok()?.as_dict().ok()?;
                        let encoding = font
                            .get_font_encoding_with_limit(self.doc, 256 * 1024)
                            .ok()?;
                        encodings.insert(name.to_vec(), encoding);
                    }
                    current = Some(name.to_vec());
                }
                "ET" | "Td" | "TD" | "T*" | "Tm" => newline(&mut self.result.text),
                "Tj" | "TJ" | "'" | "\"" => {
                    if matches!(op.operator.as_str(), "'" | "\"") {
                        newline(&mut self.result.text)
                    }
                    let encoding = encodings.get(current.as_ref()?)?;
                    let items = match args.last()? {
                        Object::Array(items) => items.as_slice(),
                        single => std::slice::from_ref(single),
                    };
                    for item in items {
                        match item {
                            Object::String(bytes, _) if bytes.len() <= 8192 => {
                                let text = encoding.bytes_to_string(bytes).ok()?;
                                if text.contains(char::REPLACEMENT_CHARACTER)
                                    || text.chars().any(char::is_control)
                                {
                                    return None;
                                }
                                self.result.text.push_str(&text);
                            }
                            Object::Integer(v) if *v < -180 => self.result.text.push(' '),
                            Object::Real(v) if *v < -180. => self.result.text.push(' '),
                            Object::Integer(_) | Object::Real(_) => {}
                            _ => return None,
                        }
                        if self.result.text.len() > 128 * 1024 {
                            return None;
                        }
                    }
                }
                _ => (),
            }
        }
        stack.is_empty().then_some(())
    }
}
fn newline(text: &mut String) {
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n')
    }
}
fn signature(obj: &Object) -> bool {
    let dict = match obj {
        Object::Dictionary(d) => d,
        Object::Array(a) => return a.iter().any(signature),
        Object::Stream(s) => &s.dict,
        _ => return false,
    };
    dict.has_type(b"Sig")
        || dict.has(b"ByteRange")
        || dict.has(b"Perms")
        || dict.get(b"FT").and_then(Object::as_name).ok() == Some(b"Sig")
        || dict.iter().any(|(_, v)| signature(v))
}
#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use lopdf::{dictionary, Object, Stream};

    pub fn sample(contents: &[&[u8]]) -> Vec<u8> {
        let mut doc = Document::with_version("1.7");
        let tree = doc.new_object_id();
        let font = doc.add_object(dictionary!{"Type"=>"Font","Subtype"=>"Type1","BaseFont"=>"Helvetica","Encoding"=>"WinAnsiEncoding"});
        let image = doc.add_object(Stream::new(dictionary!{"Type"=>"XObject","Subtype"=>"Image","Width"=>1,"Height"=>1,"BitsPerComponent"=>8,"ColorSpace"=>"DeviceGray"},vec![180]));
        let resources = doc.add_object(
            dictionary! {"Font"=>dictionary!{"F"=>font},"XObject"=>dictionary!{"Im"=>image}},
        );
        let mut ids = Vec::new();
        for &page in contents {
            let contents = doc.add_object(Stream::new(dictionary! {}, page.to_vec()));
            let id=doc.add_object(dictionary!{"Type"=>"Page","Parent"=>tree,"MediaBox"=>vec![0.into(),0.into(),600.into(),400.into()],"Resources"=>resources,"Contents"=>contents});
            ids.push(Object::Reference(id));
        }
        doc.set_object(
            tree,
            dictionary! {"Type"=>"Pages","Kids"=>ids,"Count"=>contents.len() as i64},
        );
        let root = doc.add_object(dictionary! {"Type"=>"Catalog","Pages"=>tree});
        doc.trailer.set("Root", root);
        let mut bytes = Vec::new();
        doc.save_to(&mut bytes).unwrap();
        bytes
    }

    pub fn protected() -> Vec<u8> {
        use lopdf::{EncryptionState, EncryptionVersion, Permissions};
        let mut doc = Document::load_mem(&sample(&[b"BT /F 12 Tf (picked) Tj ET"])).unwrap();
        let id = Object::string_literal("Mika-test-input1");
        doc.trailer.set("ID", vec![id.clone(), id]);
        let state = EncryptionState::try_from(EncryptionVersion::V2 {
            document: &doc,
            owner_password: "synthetic fixture owner",
            user_password: "synthetic fixture reader",
            key_length: 128,
            permissions: Permissions::empty(),
        })
        .unwrap();
        doc.encrypt(&state).unwrap();
        let mut bytes = vec![];
        doc.save_to(&mut bytes).unwrap();
        bytes
    }
    #[test]
    fn protected_and_signature_fields_never_become_editable() {
        assert!(matches!(Pdf::open(&protected()), Err(Error::PdfProtected)));
        let mut doc = Document::load_mem(&sample(&[b""])).unwrap();
        doc.add_object(dictionary! {"FT"=>"Sig", "T"=>Object::string_literal("Signature")});
        let mut bytes = vec![];
        doc.save_to(&mut bytes).unwrap();
        assert!(Pdf::open(&bytes).unwrap().signed);
    }

    #[test]
    fn layers_keep_page_numbers_and_detect_raster_content() {
        let data = sample(&[
            b"BT /F 12 Tf 100 100 Td (Order 017) Tj ET",
            b"q 600 0 0 400 0 0 cm /Im Do Q",
            b"/Im Do BT /F 12 Tf 3 Tr (ghost) Tj ET",
        ]);
        let pdf = Pdf::open(&data).unwrap();
        assert_eq!(pdf.ids.len(), 3);
        let first = pdf.layer(0).unwrap();
        assert!(!first.image);
        assert_eq!(first.text.trim(), "Order 017");
        let second = pdf.layer(1).unwrap();
        assert!(second.image && second.text.is_empty());
        let third = pdf.layer(2).unwrap();
        assert!(third.image && third.text.contains("ghost"));
        assert!(pdf.layer(3).is_none());
    }

    #[test]
    fn text_in_a_nested_form_is_compared_and_recursive_forms_are_rejected() {
        let mut d = Document::load_mem(&sample(&[b"/Form Do"])).unwrap();
        let page = d.get_pages()[&1];
        let res = d
            .get_dictionary(page)
            .unwrap()
            .get(b"Resources")
            .unwrap()
            .as_reference()
            .unwrap();
        let form = d.add_object(Stream::new(
            dictionary! {"Type"=>"XObject","Subtype"=>"Form","BBox"=>vec![0.into(),0.into(),600.into(),400.into()],"Resources"=>res},
            b"BT /F 12 Tf 3 Tr (017) Tj ET".to_vec()));
        d.get_dictionary_mut(res)
            .unwrap()
            .set("XObject", dictionary! {"Form"=>form});
        let mut bytes = vec![];
        d.save_to(&mut bytes).unwrap();
        let pdf = Pdf::open(&bytes).unwrap();
        let layer = pdf.layer(0).unwrap();
        assert_eq!(layer.text, "017");
        assert!(layer.image);
        d.get_object_mut(form)
            .unwrap()
            .as_stream_mut()
            .unwrap()
            .set_plain_content(b"/Form Do".to_vec());
        bytes.clear();
        d.save_to(&mut bytes).unwrap();
        assert!(Pdf::open(&bytes).unwrap().layer(0).is_none());
    }

    #[test]
    fn broken_stream_references_do_not_count_as_empty_layers() {
        let mut pdf = Pdf::open(&sample(&[b"BT /F 12 Tf (ok) Tj ET"])).unwrap();
        let id = pdf.ids[0];
        pdf.doc
            .get_dictionary_mut(id)
            .unwrap()
            .set("Contents", Object::Reference((7777, 0)));
        assert!(pdf.layer(0).is_none());
    }

    #[test]
    fn compressed_content_is_bounded_per_page_without_losing_the_next_page() {
        let mut d = Document::load_mem(&sample(&[b"", b"BT /F 12 Tf (next) Tj ET"])).unwrap();
        let id = d.get_page_contents(d.get_pages()[&1])[0];
        let mut stream = Stream::new(dictionary! {}, vec![b' '; 3_000_000]);
        stream.compress().unwrap();
        d.set_object(id, stream);
        let mut buf = vec![];
        d.save_to(&mut buf).unwrap();
        let pdf = Pdf::open(&buf).unwrap();
        assert!(pdf.layer(0).is_none());
        assert_eq!(pdf.layer(1).unwrap().text.trim(), "next");
    }

    #[test]
    #[ignore = "needs MIKA_TEST_EXAMPLES from Mika-examples.zip"]
    fn real_control_pdf_keeps_cyrillic_and_leading_zero() {
        let dir = std::path::PathBuf::from(std::env::var_os("MIKA_TEST_EXAMPLES").unwrap());
        let data = std::fs::read(dir.join("04_Формы/Заполнено.pdf")).unwrap();
        let pdf = Pdf::open(&data).unwrap();
        let layer = pdf.layer(0).unwrap();
        assert!(
            layer.text.contains("Выручка")
                && layer.text.contains("017")
                && layer.text.contains("96200")
        );
        assert_eq!(layer.text.matches("96200").count(), 1);
    }
}
