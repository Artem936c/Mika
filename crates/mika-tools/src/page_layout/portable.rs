//! Portable preview for PNG. A platform with no Windows OCR must still
//! report that limitation and must not silently publish an unchecked layer.
use super::*;

pub(super) struct Portable {
    picture: Option<Raster>,
    pages: u32,
}
impl Portable {
    pub(super) fn open(bytes: &[u8], pdf: Option<&Pdf>) -> Result<Self, Error> {
        if let Some(pdf) = pdf {
            return Ok(Self {
                picture: None,
                pages: pdf.ids.len() as u32,
            });
        }
        let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = decoder.read_info().map_err(|_| Error::Unreadable)?;
        let (w, h) = reader.info().size();
        if w.max(h) > geometry::MAX_SIDE || reader.info().animation_control.is_some() {
            return Err(Error::Many);
        }
        let mut raw = vec![0; reader.output_buffer_size()];
        let info = reader.next_frame(&mut raw).map_err(|_| Error::Unreadable)?;
        let mut rgb = Vec::with_capacity((w * h * 3) as usize);
        for p in raw.chunks_exact(info.color_type.samples()) {
            let (r, g, b, a) = match *p {
                [v] => (v, v, v, 255),
                [v, a] => (v, v, v, a),
                [r, g, b] => (r, g, b, 255),
                [r, g, b, a] => (r, g, b, a),
                _ => return Err(Error::Unreadable),
            };
            rgb.extend([r, g, b].map(|v| opaque(v, a)));
        }
        Ok(Self {
            picture: Some(Raster::new(w, h, rgb).map_err(|_| Error::Unreadable)?),
            pages: 1,
        })
    }
}
impl Reader for Portable {
    fn count(&self) -> u32 {
        self.pages
    }
    fn installed(&self) -> Vec<Language> {
        vec![]
    }
    fn render(&self, _: usize) -> Result<Raster, Status> {
        self.picture.clone().ok_or(Status::Render)
    }
    fn recognize(&self, _: &Raster, _: Language) -> Result<Ocr, Status> {
        Err(Status::NoLanguage)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    #[test]
    fn portable_preview_does_not_claim_ocr_or_leak_unchecked_text() {
        let raster = Raster::new(64, 48, vec![16; 64 * 48 * 3]).unwrap();
        let bytes = STANDARD.decode(raster.png().unwrap()).unwrap();
        let reader = Portable::open(&bytes, None).unwrap();
        let mut scan = read_pages(&reader, None, 0, None, 60, &|| true).unwrap();
        assert_eq!(scan.pages[0].status, Status::NoLanguage);
        assert!(scan.fragment(&reader, 1, None).unwrap().proof.is_none());
        assert!(scan.export(false).is_err());
        let data = pdf::tests::sample(&[b"BT /F 12 Tf 3 Tr (HIDDEN_TEXT) Tj ET"]);
        let pdf = Pdf::open(&data).unwrap();
        let reader = Portable::open(&data, Some(&pdf)).unwrap();
        let scan = read_pages(&reader, Some(&pdf), 0, None, 60, &|| true).unwrap();
        assert!(!serde_json::to_string(&scan)
            .unwrap()
            .contains("HIDDEN_TEXT"));
    }
}
