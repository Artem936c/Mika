use super::Status;
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use serde::Serialize;

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}
#[derive(Clone, Debug)]
pub(crate) struct Raster {
    pub w: u32,
    pub h: u32,
    pub rgb: Vec<u8>,
}
#[derive(Serialize)]
pub struct Fragment {
    pub width: u32,
    pub height: u32,
    pub mark: Option<Rect>,
    pub png: String,
}

/// Orientations are clockwise, measured from the EXIF-corrected rendering.
/// Rectangles use the upper left corner and exclusive lower/right boundaries.
impl Rect {
    pub(crate) fn inside(self, w: u32, h: u32) -> bool {
        self.w > 0
            && self.h > 0
            && self.x.checked_add(self.w).is_some_and(|x| x <= w)
            && self.y.checked_add(self.h).is_some_and(|y| y <= h)
    }
    pub(crate) fn union(self, b: Self) -> Self {
        let (x, y) = (self.x.min(b.x), self.y.min(b.y));
        Self {
            x,
            y,
            w: (self.x + self.w).max(b.x + b.w) - x,
            h: (self.y + self.h).max(b.y + b.h) - y,
        }
    }
    pub(crate) fn original(self, w: u32, h: u32, turn: u16, skew: f32) -> Self {
        let m = Mapping::new(w, h, turn, skew);
        let (mut x, mut y, mut end_x, mut end_y) = (w, h, 0, 0);
        for a in [self.x, self.x + self.w] {
            for b in [self.y, self.y + self.h] {
                let (u, v) = m.point(a as f32, b as f32);
                x = x.min(u.floor() as u32);
                y = y.min(v.floor() as u32);
                end_x = end_x.max(u.ceil() as u32).min(w);
                end_y = end_y.max(v.ceil() as u32).min(h);
            }
        }
        Self {
            x,
            y,
            w: end_x.saturating_sub(x),
            h: end_y.saturating_sub(y),
        }
    }
    fn expanded(self, w: u32, h: u32) -> Self {
        let dx = (self.h * 8).clamp(75, 500);
        let dy = (self.h * 2).clamp(28, 160);
        let x = self.x.saturating_sub(dx);
        let y = self.y.saturating_sub(dy);
        Self {
            x,
            y,
            w: (self.x + self.w + dx).min(w) - x,
            h: (self.y + self.h + dy).min(h) - y,
        }
    }
}

// A single inverse map is shared by the rasterizer and source coordinates.
struct Mapping {
    w: u32,
    h: u32,
    cos: f32,
    sin: f32,
    x: f32,
    y: f32,
}
impl Mapping {
    fn new(w: u32, h: u32, turn: u16, skew: f32) -> Self {
        let (a, b) = if turn.is_multiple_of(180) {
            (w, h)
        } else {
            (h, w)
        };
        let (s, c) = skew.to_radians().sin_cos();
        let (sin, cos) = match turn {
            90 => (c, -s),
            180 => (-s, -c),
            270 => (-c, s),
            _ => (s, c),
        };
        Self {
            w: a,
            h: b,
            cos,
            sin,
            x: (w as f32 - cos * a as f32 - sin * b as f32) * 0.5,
            y: (h as f32 + sin * a as f32 - cos * b as f32) * 0.5,
        }
    }
    fn point(&self, x: f32, y: f32) -> (f32, f32) {
        (
            self.cos * x + self.sin * y + self.x,
            -self.sin * x + self.cos * y + self.y,
        )
    }
}

pub(crate) const MAX_SIDE: u32 = 2400;
impl Raster {
    pub(crate) fn new(w: u32, h: u32, rgb: Vec<u8>) -> Result<Self, Status> {
        if w == 0 || h == 0 || w.max(h) > MAX_SIDE || rgb.len() != (w * h * 3) as usize {
            return Err(Status::Limit);
        }
        Ok(Self { w, h, rgb })
    }
    pub(crate) fn align(&self, turn: u16, skew: f32) -> Result<Self, Status> {
        if !matches!(turn, 0 | 90 | 180 | 270) || !(-15.0..=15.0).contains(&skew) {
            return Err(Status::Render);
        }
        if turn == 0 && skew == 0. {
            return Ok(self.clone());
        }
        let m = Mapping::new(self.w, self.h, turn, skew);
        let mut rgb = vec![255; self.rgb.len()];
        for y in 0..m.h {
            for x in 0..m.w {
                let (u, v) = m.point(x as f32 + 0.5, y as f32 + 0.5);
                if u >= 0. && u < self.w as f32 && v >= 0. && v < self.h as f32 {
                    let a = ((v as u32 * self.w + u as u32) * 3) as usize;
                    let b = ((y * m.w + x) * 3) as usize;
                    rgb[b..b + 3].copy_from_slice(&self.rgb[a..a + 3]);
                }
            }
        }
        Self::new(m.w, m.h, rgb)
    }
    pub(crate) fn crop(&self, a: Rect) -> Self {
        let mut rgb = Vec::with_capacity((a.w * a.h * 3) as usize);
        for y in a.y..a.y + a.h {
            let start = ((y * self.w + a.x) * 3) as usize;
            rgb.extend_from_slice(&self.rgb[start..start + (a.w * 3) as usize]);
        }
        Self {
            w: a.w,
            h: a.h,
            rgb,
        }
    }
    pub(crate) fn fit(&self, side: u32) -> Self {
        let longest = self.w.max(self.h);
        if longest <= side {
            return self.clone();
        }
        let w = (self.w * side / longest).max(1);
        let h = (self.h * side / longest).max(1);
        let mut rgb = Vec::with_capacity((w * h * 3) as usize);
        for y in 0..h {
            for x in 0..w {
                let i = ((y * self.h / h * self.w + x * self.w / w) * 3) as usize;
                rgb.extend_from_slice(&self.rgb[i..i + 3]);
            }
        }
        Self { w, h, rgb }
    }
    pub(crate) fn fragment(&self, area: Option<Rect>) -> Result<Fragment, Status> {
        let (frame, mark) = match area {
            None => (self.fit(1100), None),
            Some(a) if a.inside(self.w, self.h) => {
                let crop = a.expanded(self.w, self.h);
                (
                    self.crop(crop),
                    Some(Rect {
                        x: a.x - crop.x,
                        y: a.y - crop.y,
                        ..a
                    }),
                )
            }
            _ => return Err(Status::Render),
        };
        Ok(Fragment {
            width: frame.w,
            height: frame.h,
            mark,
            png: frame.png()?,
        })
    }
    pub(crate) fn png(&self) -> Result<String, Status> {
        let mut buf = vec![];
        {
            let mut writer = png::Encoder::new(&mut buf, self.w, self.h);
            writer.set_color(png::ColorType::Rgb);
            writer.set_depth(png::BitDepth::Eight);
            writer.set_compression(png::Compression::Fast);
            writer
                .write_header()
                .map_err(|_| Status::Render)?
                .write_image_data(&self.rgb)
                .map_err(|_| Status::Render)?;
        }
        Ok(BASE64.encode(buf))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn original_region_and_pixels_survive_turns_and_deskew() {
        let mut rgb = vec![255; 3 * 300 * 200];
        for y in 60..90 {
            for x in 10..50 {
                rgb[(y * 300 + x) * 3..(y * 300 + x) * 3 + 3].copy_from_slice(&[12, 80, 140]);
            }
        }
        let frame = Raster::new(300, 200, rgb).unwrap();
        let rotated = frame.align(90, 0.).unwrap();
        assert_eq!((rotated.w, rotated.h), (200, 300));
        let mark = Rect {
            x: 110,
            y: 10,
            w: 30,
            h: 40,
        };
        assert_eq!(
            mark.original(300, 200, 90, 0.),
            Rect {
                x: 10,
                y: 60,
                w: 40,
                h: 30
            }
        );
        let part = rotated.crop(mark);
        assert_eq!(part.rgb, [12, 80, 140].repeat(30 * 40));
        let frame2 = frame.align(90, 2.5).unwrap();
        let turned_back = frame2.align(270, -2.5).unwrap();
        let middle = turned_back.crop(Rect {
            x: 24,
            y: 71,
            w: 8,
            h: 8,
        });
        assert_eq!(middle.rgb, [12, 80, 140].repeat(8 * 8));
        let preview = rotated.fragment(Some(mark)).unwrap();
        assert!(preview.mark.unwrap().x < preview.width);
        assert_eq!(preview.mark.unwrap().w, 30);
        let bytes = BASE64.decode(preview.png).unwrap();
        let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
        let mut reader = decoder.read_info().unwrap();
        let mut pixels = vec![0; reader.output_buffer_size()];
        let output = reader.next_frame(&mut pixels).unwrap();
        assert_eq!(
            (output.width, output.height),
            (preview.width, preview.height)
        );
        let p = preview.mark.unwrap();
        let offset = ((p.y * output.width + p.x) * 3) as usize;
        assert_eq!(&pixels[offset..offset + 3], &[12, 80, 140]);
    }

    #[test]
    fn invalid_dimensions_turns_and_ocr_areas_are_rejected() {
        assert!(Raster::new(0, 12, vec![]).is_err());
        assert!(Raster::new(u32::MAX, u32::MAX, vec![]).is_err());
        let p = Raster::new(100, 200, vec![255; 3 * 100 * 200]).unwrap();
        assert!(p.align(13, 0.).is_err());
        assert!(p.align(90, f32::NAN).is_err());
        assert!(p.align(90, 47.).is_err());
        assert!(p
            .fragment(Some(Rect {
                x: 20,
                y: 0,
                w: u32::MAX,
                h: 5
            }))
            .is_err());
    }
}
