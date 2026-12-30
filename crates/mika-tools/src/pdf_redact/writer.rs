//! Start with an empty document. Only the selected pixel plane is encoded.
//! No objects, text, embedded programs or previous file bytes are imported.
use super::*;
use crate::pdf_pages::{encode_pdf, MAX_BYTES};
use flate2::{write::ZlibEncoder, Compression};
use lopdf::{dictionary, Document, Object, Stream};
use std::io::Write;

pub(super) struct Writer {
    doc: Document,
    pages: Vec<Object>,
    budget: usize,
}
impl Writer {
    pub(super) fn new() -> Self {
        let mut doc = Document::with_version("1.4");
        let catalog = doc.new_object_id();
        let tree = doc.new_object_id();
        doc.set_object(catalog, dictionary! {"Type"=>"Catalog","Pages"=>tree});
        doc.trailer.set("Root", catalog);
        Self {
            doc,
            pages: vec![],
            budget: MAX_BYTES,
        }
    }
    pub(super) fn add(
        &mut self,
        mut frame: Raster,
        (width, height): (f64, f64),
        areas: &[Rect],
    ) -> Result<(), Error> {
        for a in areas {
            if !a.inside(frame.w, frame.h) {
                return Err(Error::RedactSelection);
            }
            for y in a.y..a.y + a.h {
                let left = ((y * frame.w + a.x) * 3) as usize;
                frame.rgb[left..left + a.w as usize * 3].fill(0);
            }
        }
        let mut compressed = ZlibEncoder::new(Vec::new(), Compression::default());
        compressed.write_all(&frame.rgb).map_err(|_| Error::Write)?;
        let payload = compressed.finish().map_err(|_| Error::Write)?;
        self.budget = self
            .budget
            .checked_sub(payload.len())
            .ok_or(Error::RedactLimit)?;
        let image=self.doc.add_object(Stream::new(dictionary!{
            "Type"=>"XObject","Subtype"=>"Image","Width"=>i64::from(frame.w),"Height"=>i64::from(frame.h),
            "ColorSpace"=>"DeviceRGB","BitsPerComponent"=>8,"Filter"=>"FlateDecode"
        },payload));
        let paint = format!("q\n{width} 0 0 {height} 0 0 cm\n/R Do\nQ\n");
        let content = self
            .doc
            .add_object(Stream::new(dictionary! {}, paint.into_bytes()));
        let sheet=self.doc.add_object(dictionary!{
            "Type"=>"Page","Parent"=>(2,0),"MediaBox"=>vec![0.into(),0.into(),width.into(),height.into()],
            "Resources"=>dictionary!{"XObject"=>dictionary!{"R"=>image}},"Contents"=>content
        });
        self.pages.push(Object::Reference(sheet));
        Ok(())
    }
    pub(super) fn finish(mut self) -> Result<Vec<u8>, Error> {
        self.doc.set_object(
            (2, 0),
            dictionary! {"Type"=>"Pages","Count"=>self.pages.len()as i64,"Kids"=>self.pages},
        );
        encode_pdf(&mut self.doc)
    }
}
