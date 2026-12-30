//! PDF page attributes inherit through the page tree. A picked rectangle
//! uses the upper-left corner of the displayed (cropped and turned) page.
use super::*;
use lopdf::{Dictionary, Document, Object, ObjectId};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Bounds(pub [f64; 4]);
impl Bounds {
    pub fn parse(doc: &Document, value: &Object) -> Result<Self> {
        let values = value.as_array().map_err(|_| Error::PdfPage)?;
        if values.len() != 4 {
            return Err(Error::PdfPage);
        }
        let mut out = [0.; 4];
        for (item, value) in out.iter_mut().zip(values) {
            let (_, v) = doc.dereference(value).map_err(|_| Error::PdfPage)?;
            *item = v.as_float_f64().map_err(|_| Error::PdfPage)?;
            if !item.is_finite() || item.abs() > 50_000. {
                return Err(Error::PdfPage);
            }
        }
        let rect = Self(out);
        if rect.width() < 1. || rect.height() < 1. || rect.width().max(rect.height()) > 14_400. {
            return Err(Error::PdfPage);
        }
        Ok(rect)
    }
    pub fn width(self) -> f64 {
        self.0[2] - self.0[0]
    }
    pub fn height(self) -> f64 {
        self.0[3] - self.0[1]
    }
    pub fn object(self) -> Object {
        Object::Array(self.0.into_iter().map(Object::Real).collect())
    }
    pub fn contains(self, item: Self) -> bool {
        let [x, y, r, t] = self.0;
        let [u, v, a, b] = item.0;
        u >= x && v >= y && a <= r && b <= t
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Sheet {
    pub media: Bounds,
    pub crop: Bounds,
    pub turn: u16,
}
pub(super) fn inherited<'a>(
    doc: &'a Document,
    id: ObjectId,
    key: &[u8],
) -> Result<Option<&'a Object>> {
    let mut page = doc.get_dictionary(id).map_err(|_| Error::PdfPage)?;
    for _ in 0..64 {
        if page.has(key) {
            return page
                .get_deref(key, doc)
                .map(Some)
                .map_err(|_| Error::PdfPage);
        }
        if !page.has(b"Parent") {
            return Ok(None);
        }
        page = page
            .get_deref(b"Parent", doc)
            .and_then(Object::as_dict)
            .map_err(|_| Error::PdfPage)?;
    }
    Err(Error::PdfPage)
}
impl Sheet {
    pub fn read(doc: &Document, id: ObjectId) -> Result<Self> {
        let media = Bounds::parse(doc, inherited(doc, id, b"MediaBox")?.ok_or(Error::PdfPage)?)?;
        let crop = match inherited(doc, id, b"CropBox")? {
            Some(obj) => Bounds::parse(doc, obj)?,
            None => media,
        };
        let angle = inherited(doc, id, b"Rotate")?
            .map(Object::as_i64)
            .transpose()
            .map_err(|_| Error::PdfPage)?
            .unwrap_or(0);
        let user_unit = inherited(doc, id, b"UserUnit")?
            .map(Object::as_float_f64)
            .transpose()
            .map_err(|_| Error::PdfPage)?
            .unwrap_or(1.);
        if !media.contains(crop) || angle % 90 != 0 || user_unit != 1. {
            return Err(Error::PdfPage);
        }
        Ok(Self {
            media,
            crop,
            turn: angle.rem_euclid(360) as u16,
        })
    }
    pub fn turned(self, turn: u16) -> Result<Self> {
        if !matches!(turn, 0 | 90 | 180 | 270) {
            return Err(Error::PdfPage);
        }
        Ok(Self {
            turn: (self.turn + turn) % 360,
            ..self
        })
    }
    pub fn size(self) -> (f64, f64) {
        match self.turn {
            0 | 180 => (self.crop.width(), self.crop.height()),
            _ => (self.crop.height(), self.crop.width()),
        }
    }
    pub fn position(self, [x, y, w, h]: [u16; 4]) -> Result<([f64; 6], f64, f64)> {
        if w == 0 || h == 0 || x.saturating_add(w) > 1000 || y.saturating_add(h) > 1000 {
            return Err(Error::PdfOverflow);
        }
        let (width, height) = self.size();
        let u = f64::from(x) * width / 1000.;
        let v = f64::from(1000 - y - h) * height / 1000.;
        let [left, bottom, right, top] = self.crop.0;
        let matrix = match self.turn {
            0 => [1., 0., 0., 1., left + u, bottom + v],
            90 => [0., 1., -1., 0., right - v, bottom + u],
            180 => [-1., 0., 0., -1., right - u, top - v],
            _ => [0., -1., 1., 0., left + v, top - u],
        };
        Ok((
            matrix,
            f64::from(w) * width / 1000.,
            f64::from(h) * height / 1000.,
        ))
    }
    pub fn put(self, target: &mut Dictionary) {
        target.set("MediaBox", self.media.object());
        target.set("CropBox", self.crop.object());
        target.set("Rotate", i64::from(self.turn));
    }
}

impl Sheet {
    pub(crate) fn view(self, rect: Bounds) -> [u16; 4] {
        let [x, y, r, t] = rect.0;
        let [a, b, c, d] = self.crop.0;
        let (w, h) = (rect.width(), rect.height());
        let (rw, rh) = self.size();
        let [left, top, width, height] = match self.turn {
            0 => [x - a, d - t, w, h],
            90 => [y - b, x - a, h, w],
            180 => [c - r, y - b, w, h],
            _ => [d - t, c - r, h, w],
        };
        [left / rw, top / rh, width / rw, height / rh].map(|v| (1000. * v).round() as u16)
    }
}
