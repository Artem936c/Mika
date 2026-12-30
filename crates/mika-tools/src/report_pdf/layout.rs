use super::{typeface::Typeface, Outline, Result, E};
use crate::word_document::Type;

type Color = [u8; 3];
const INK: Color = [36, 31, 64];
const PURPLE: Color = [68, 55, 119];
const SUB: Color = [80, 77, 102];
const FAINT: Color = [227, 224, 239];
const WHITE: Color = [255, 255, 255];
const LEFT: f64 = 50.;
const WIDTH: f64 = 495.;
pub(super) const HEIGHT: f64 = 842.;
pub(super) enum Item {
    Text {
        words: String,
        x: f64,
        y: f64,
        size: f64,
        bold: bool,
        color: Color,
    },
    Box {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        color: Color,
    },
}
#[derive(Clone, Copy)]
struct Ink {
    size: f64,
    bold: bool,
    color: Color,
}
fn regular(size: f64, color: Color) -> Ink {
    Ink {
        size,
        bold: false,
        color,
    }
}
fn heading(size: f64, color: Color) -> Ink {
    Ink {
        size,
        bold: true,
        color,
    }
}
pub(super) struct Page {
    pub items: Vec<Item>,
    pub fonts: [Typeface; 2],
}
impl Page {
    fn font(&self, style: Ink) -> &Typeface {
        &self.fonts[usize::from(style.bold)]
    }
    fn text(&mut self, s: &str, x: f64, y: f64, max: f64, style: Ink) -> Result<()> {
        let advance = self.font(style).width(s, style.size)?;
        if x < LEFT - 0.1
            || advance > max + 0.1
            || x + advance > LEFT + WIDTH + 0.1
            || y < 30.
            || y > HEIGHT - 30.
        {
            return Err(E::Layout);
        }
        if !s.is_empty() {
            self.items.push(Item::Text {
                words: s.to_string(),
                x,
                y,
                size: style.size,
                bold: style.bold,
                color: style.color,
            })
        }
        Ok(())
    }
    fn rect(&mut self, y: f64, h: f64, color: Color) {
        self.items.push(Item::Box {
            x: LEFT,
            y,
            w: WIDTH,
            h,
            color,
        })
    }
    fn paragraph(&mut self, s: &str, top: f64, style: Ink) -> Result<f64> {
        let mut line = String::new();
        let mut y = top;
        for word in s.split(' ') {
            let length = line.len();
            if length > 0 {
                line.push(' ')
            }
            line.push_str(word);
            if self.font(style).width(&line, style.size)? > WIDTH {
                if length == 0 {
                    return Err(E::Layout);
                }
                line.truncate(length);
                self.text(&line, LEFT, y, WIDTH, style)?;
                y += style.size * 1.42;
                line = word.into();
            }
        }
        self.text(&line, LEFT, y, WIDTH, style)?;
        Ok(y)
    }
    fn table(&mut self, doc: &Outline, mut y: f64) -> Result<f64> {
        let cols = [144., 94., 133., 124.];
        for (i, r) in doc.rows.iter().enumerate() {
            let last = i + 1 == doc.rows.len();
            let ink = if i == 0 {
                heading(10., WHITE)
            } else if last {
                heading(10.5, PURPLE)
            } else {
                regular(10., INK)
            };
            let fill = if i == 0 {
                [48, 40, 84]
            } else if last {
                [238, 234, 254]
            } else if i % 2 == 0 {
                [248, 247, 252]
            } else {
                WHITE
            };
            let height = if i == 0 { 29. } else { 32. };
            self.rect(y, height, fill);
            let mut x = LEFT;
            for (c, (s, w)) in r.iter().zip(cols).enumerate() {
                let style = if i != 0 && c == 3 {
                    regular(9., SUB)
                } else {
                    ink
                };
                let width = self.font(style).width(s, style.size)?;
                let left = if c == 2 { x + w - 8. - width } else { x + 8. };
                self.text(s, left, y + height / 2. + 3.8, w - 16., style)?;
                x += w;
            }
            y += height;
            self.rect(y - 0.5, 0.5, FAINT)
        }
        Ok(y)
    }
    pub fn prepare(doc: &Outline) -> Result<Self> {
        doc.check()?;
        if doc.kind != Type::Monthly {
            return Err(E::UnsupportedTemplate);
        }
        let mut p = Self {
            items: vec![],
            fonts: [Typeface::new(false)?, Typeface::new(true)?],
        };
        p.text(
            &doc.heading.to_uppercase(),
            LEFT,
            48.,
            WIDTH,
            heading(10., PURPLE),
        )?;
        let y = p.paragraph(&doc.lead, 98., heading(19., INK))?;
        let y = p.paragraph(&doc.summary, y + 30., regular(12., PURPLE))?;
        let title = heading(13.5, INK);
        p.text(&doc.section, LEFT, y + 49., WIDTH - 10., title)?;
        let pos = p.font(title).width(&doc.section, title.size)?;
        p.text("1", LEFT + pos + 2., y + 43., 8., regular(8., INK))?;
        let y = p.table(doc, y + 66.)?;
        p.text(&doc.detail_title, LEFT, y + 42., WIDTH, title)?;
        if p.paragraph(&doc.detail, y + 66., regular(11., INK))? > 688. {
            return Err(E::Layout);
        }
        p.rect(734., 0.75, FAINT);
        let last = p.paragraph(&format!("1  {}", doc.footnote), 752., regular(9., SUB))?;
        if last > 778. {
            return Err(E::Layout);
        }
        p.text("Страница 1", LEFT, 802., WIDTH, regular(9., SUB))?;
        Ok(p)
    }
}
