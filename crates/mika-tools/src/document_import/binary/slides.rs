//! PowerPoint 97 record containers. Count and read only slide stories, not
//! master layouts, comments, thumbnails, notes or user-edit history.
use super::*;

#[derive(Default)]
struct Deck {
    count: usize,
    slides: usize,
    pictures: usize,
    text: Vec<String>,
    bytes: usize,
    revisions: usize,
}
impl Deck {
    fn visit(&mut self, mut bytes: &[u8], depth: usize, on_slide: bool) -> Result<()> {
        if depth > 32 {
            return Err(Error::ImportLimit);
        }
        while !bytes.is_empty() {
            self.count += 1;
            if self.count > 100_000 {
                return Err(Error::ImportLimit);
            }
            let flags = u16le(bytes, 0)?;
            let kind = u16le(bytes, 2)?;
            let size = u32le(bytes, 4)? as usize;
            let body = part(bytes, 8, size)?;
            bytes = &bytes[8 + size..];
            match kind {
                1006 if depth == 0 => self.slides += 1,
                1017 if on_slide && u16le(body, 10)? & 4 != 0 => return Err(Error::ImportHidden),
                1024 if u32le(body, 4)? != 0 => return Err(Error::ImportMacro),
                1033 | 4046 | 4055 | 4063 | 4103 => return Err(Error::ImportExternal),
                4078 | 4091 | 4113 | 4114 => return Err(Error::ImportObject),
                4085 => {
                    self.revisions += 1;
                    if self.revisions > 1 {
                        return Err(Error::ImportLayout);
                    }
                }
                4000 | 4008 if on_slide => {
                    self.bytes = self.bytes.checked_add(size).ok_or(BAD)?;
                    if self.bytes > 2 * MAX_TEXT {
                        return Err(Error::ImportLimit);
                    }
                    let s = if kind == 4000 {
                        utf16(body)?
                    } else {
                        body.iter().map(|b| char::from(*b)).collect()
                    };
                    self.text.extend(
                        s.split(char::is_control)
                            .map(str::trim)
                            .filter(|v| !v.is_empty())
                            .map(str::to_owned),
                    )
                }
                0xf00a if on_slide && flags >> 4 == 75 => self.pictures += 1,
                _ => {}
            }
            if flags & 15 == 15 || kind == 0xf00d {
                self.visit(body, depth + 1, on_slide || kind == 1006)?;
            }
        }
        Ok(())
    }
}
pub(super) fn read(file: &mut Compound<'_>) -> Result<Pages> {
    let current = stream(file, "Current User")?;
    if u32le(&current, 12)? == 0xf3d1c4df {
        return Err(Error::ImportProtected);
    }
    let raw = stream(file, "PowerPoint Document")?;
    let mut deck = Deck::default();
    deck.visit(&raw, 0, false)?;
    if !(1..=32).contains(&deck.slides) || deck.revisions != 1 {
        return Err(Error::ImportLayout);
    }
    Ok(Pages {
        slides: Some(deck.slides),
        pictures: Some(deck.pictures),
        text: deck.text,
        ..Pages::default()
    })
}
