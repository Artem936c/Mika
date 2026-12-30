//! Independently render the just-written bytes. OCR sees no expected input,
//! coordinates or suggestions and runs on every page, including unedited ones.
use super::*;
use crate::page_layout::MAX_WORDS;

fn visible(rendered: &Raster, decoded: &Raster, page: &Page) -> Check<()> {
    require((rendered.w, rendered.h) == (page.width, page.height))?;
    for r in &page.areas {
        let dx = 2.min(r.w / 4);
        let dy = 2.min(r.h / 4);
        for y in r.y + dy..r.y + r.h - dy {
            let start = ((y * rendered.w + r.x + dx) * 3) as usize;
            let end = start + ((r.w - 2 * dx) * 3) as usize;
            require(rendered.rgb[start..end].iter().all(|v| *v <= 26))?;
        }
    }
    // Exact preservation outside the target is checked on the decoded
    // image. Readers can introduce small differences while resampling.
    let difference = rendered
        .rgb
        .iter()
        .zip(&decoded.rgb)
        .map(|(a, b)| u64::from(a.abs_diff(*b)))
        .sum::<u64>();
    require(difference <= decoded.rgb.len() as u64 * 9)
}

pub(super) struct Readback<'a> {
    expected: &'a Expectations,
    retained: Vec<bool>,
    budget: usize,
}
impl<'a> Readback<'a> {
    pub(super) fn new(expected: &'a Expectations) -> Self {
        Self {
            expected,
            retained: vec![false; expected.retained.len()],
            budget: 4_000_000,
        }
    }
    fn note(&mut self, words: &[crate::sys::OcrWord], primary: bool) -> Check<bool> {
        if words.len() > MAX_WORDS {
            return Err(Error::RedactLimit);
        }
        let mut search = String::new();
        let mut plain = String::new();
        let mut starts = vec![];
        for word in words {
            let s = &word.text;
            if s.len() > 1024 || s.chars().any(char::is_control) {
                return Err(Error::RedactOcr);
            }
            self.budget = self.budget.checked_sub(s.len()).ok_or(Error::RedactLimit)?;
            search.push_str(&key(s, true));
            let part = key(s, false);
            if !part.is_empty() {
                starts.push(plain.len());
                plain.push_str(&part);
            }
        }
        if self
            .expected
            .private
            .iter()
            .any(|stamp| stamp.present(&search))
        {
            return Err(Error::RedactResidual);
        }
        if primary {
            starts.push(plain.len());
            for (i, stamp) in self.expected.retained.iter().enumerate() {
                self.retained[i] |= starts.iter().any(|start| {
                    let end = start + stamp.size;
                    starts.binary_search(&end).is_ok()
                        && stamp.matches(&plain.as_bytes()[*start..end])
                });
            }
        }
        Ok(!plain.is_empty())
    }
    pub(super) fn check(
        &mut self,
        reader: &dyn Reader,
        index: usize,
        page: &Page,
        decoded: &Raster,
        live: &dyn Fn() -> bool,
    ) -> Check<()> {
        let frame = reader.render(index).map_err(|_| BLOCK)?;
        visible(&frame, decoded, page)?;
        let languages = reader.installed();
        if !languages.contains(&page.language) {
            return Err(Error::RedactOcr);
        }
        let mut read = false;
        for delta in [0, 90, 180, 270] {
            active(live)?;
            let turn = (page.turn + delta) % 360;
            let rotated;
            let image = if turn == 0 {
                &frame
            } else {
                rotated = frame.align(turn, 0.).map_err(|_| BLOCK)?;
                &rotated
            };
            for &language in &languages {
                active(live)?;
                let result = reader
                    .recognize(image, language)
                    .map_err(|_| Error::RedactOcr)?;
                if !result.angle.is_finite() {
                    return Err(Error::RedactOcr);
                }
                let found = self.note(&result.words, delta == 0)?;
                read |= delta == 0 && language == page.language && found;
            }
        }
        for area in &page.probes {
            if self.retained.iter().all(|b| *b) {
                break;
            }
            active(live)?;
            let crop = frame.crop(*area).align(page.turn, 0.).map_err(|_| BLOCK)?;
            let result = reader
                .recognize(&crop, page.language)
                .map_err(|_| Error::RedactOcr)?;
            if !result.angle.is_finite() {
                return Err(Error::RedactOcr);
            }
            read |= self.note(&result.words, true)?;
        }
        if !read {
            return Err(Error::RedactOcr);
        }
        Ok(())
    }
    pub(super) fn finish(&self) -> Check<()> {
        self.retained
            .iter()
            .all(|b| *b)
            .then_some(())
            .ok_or(Error::RedactKept)
    }
}
