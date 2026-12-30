//! Exact text patches. Keep encoding, line endings, and every byte outside
//! the chosen passage. Nothing in Markdown is executed or fetched.
use serde::{Deserialize, Serialize};
use std::ops::Range;
const MAX: usize = 1_500_000;

#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Charset {
    Utf8,
    Windows1251,
    Utf16Le,
}
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TextError {
    Encoding,
    TooLarge,
    ProtectedText,
    InvalidText,
    Conflict,
}
type Result<T> = std::result::Result<T, TextError>;

#[derive(Clone, Serialize, PartialEq, Eq, Debug)]
pub struct Detection {
    pub charset: Charset,
    pub options: Vec<Charset>,
}
pub fn detect(bytes: &[u8]) -> Result<Detection> {
    if bytes.len() > MAX {
        return Err(TextError::TooLarge);
    }
    let options: Vec<_> = [Charset::Utf8, Charset::Windows1251, Charset::Utf16Le]
        .into_iter()
        .filter(|&c| decode(bytes, c).is_ok() && (c != Charset::Windows1251 || !bytes.is_ascii()))
        .collect();
    Ok(Detection {
        charset: *options.first().ok_or(TextError::Encoding)?,
        options,
    })
}
pub(crate) fn decode(bytes: &[u8], charset: Charset) -> Result<(String, bool)> {
    use TextError::Encoding;
    if bytes.len() > MAX {
        return Err(TextError::TooLarge);
    }
    let (utf8, utf16) = (
        bytes.starts_with(b"\xef\xbb\xbf"),
        bytes.starts_with(b"\xff\xfe"),
    );
    if bytes.starts_with(b"\xfe\xff")
        || (utf8 && charset != Charset::Utf8)
        || (utf16 && charset != Charset::Utf16Le)
    {
        return Err(Encoding);
    }
    let s = match charset {
        Charset::Utf8 => std::str::from_utf8(&bytes[if utf8 { 3 } else { 0 }..])
            .map_err(|_| Encoding)?
            .to_owned(),
        Charset::Windows1251 => encoding_rs::WINDOWS_1251
            .decode_without_bom_handling_and_without_replacement(bytes)
            .ok_or(Encoding)?
            .into_owned(),
        Charset::Utf16Le if utf16 => encoding_rs::UTF_16LE
            .decode_without_bom_handling_and_without_replacement(&bytes[2..])
            .ok_or(Encoding)?
            .into_owned(),
        _ => return Err(Encoding),
    };
    if s.chars()
        .any(|c| c.is_control() && !matches!(c, '\t' | '\r' | '\n'))
        || encode(&s, charset, utf8 || utf16)? != bytes
    {
        return Err(Encoding);
    }
    Ok((s, utf8 || utf16))
}
fn encode(s: &str, c: Charset, bom: bool) -> Result<Vec<u8>> {
    let bytes = match c {
        Charset::Utf8 if bom => [b"\xef\xbb\xbf".as_slice(), s.as_bytes()].concat(),
        Charset::Utf8 => s.as_bytes().to_vec(),
        Charset::Utf16Le => [0xff, 0xfe]
            .into_iter()
            .chain(s.encode_utf16().flat_map(u16::to_le_bytes))
            .collect(),
        Charset::Windows1251 => {
            let (encoded, _, loss) = encoding_rs::WINDOWS_1251.encode(s);
            if loss {
                return Err(TextError::Encoding);
            }
            encoded.into_owned()
        }
    };
    if bytes.len() > MAX {
        return Err(TextError::TooLarge);
    }
    Ok(bytes)
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Passage {
    pub heading: String,
    pub start: usize,
    pub end: usize,
    pub sample: String,
    #[serde(skip)]
    range: Range<usize>,
}
#[derive(Serialize)]
pub struct Document {
    pub charset: Charset,
    pub markdown: bool,
    pub passages: Vec<Passage>,
    pub protected: usize,
    #[serde(skip)]
    text: String,
    #[serde(skip)]
    bom: bool,
}

mod markdown;
fn plain(line: &str) -> bool {
    let s = line.trim_start();
    !s.is_empty()
        && !line.starts_with("    ")
        && !line.starts_with('\t')
        && !s.starts_with(['#', '>', '*', '+', '-', '|', '~', '=', ':', '_'])
        && !s.contains(['`', '[', ']', '<', '>', '|'])
        && !s.contains("://")
        && !s
            .trim_start_matches(|c: char| c.is_ascii_digit())
            .starts_with(". ")
}

pub fn preview_text(bytes: &[u8], charset: Charset, markdown: bool) -> Result<Document> {
    let (text, bom) = decode(bytes, charset)?;
    let mut passages = Vec::new();
    let mut lines = Vec::new();
    let (mut pos, mut nonempty) = (0, 0);
    for (i, line) in text.split_inclusive('\n').enumerate() {
        if i >= 40_000 {
            return Err(TextError::TooLarge);
        }
        let start = pos;
        lines.push(start);
        pos += line.len();
        let raw = line
            .strip_suffix("\r\n")
            .unwrap_or_else(|| line.trim_end_matches('\n'));
        if raw.contains('\r') {
            return Err(TextError::InvalidText);
        }
        if raw.trim().is_empty() {
            continue;
        }
        nonempty += 1;
        if !markdown {
            if passages.len() >= 5000 {
                return Err(TextError::TooLarge);
            }
            passages.push(Passage {
                heading: String::new(),
                start: i + 1,
                end: i + 1,
                sample: raw.trim().chars().take(100).collect(),
                range: start..start + raw.len(),
            });
        }
    }
    if markdown {
        passages = markdown::passages(&text, &lines)?;
    }
    let protected = nonempty - passages.iter().map(|p| p.end + 1 - p.start).sum::<usize>();
    Ok(Document {
        charset,
        markdown,
        passages,
        protected,
        text,
        bom,
    })
}
impl Document {
    fn selected(&self, start: usize) -> Result<&Passage> {
        self.passages
            .iter()
            .find(|v| v.start == start)
            .ok_or(TextError::ProtectedText)
    }
    pub fn content(&self, start: usize) -> Result<String> {
        let body = &self.text[self.selected(start)?.range.clone()];
        if body.len() > 32_768 {
            return Err(TextError::TooLarge);
        }
        Ok(body.replace("\r\n", "\n"))
    }
    pub fn patch(&self, start: usize, replacement: &str) -> Result<Vec<u8>> {
        let picked = self.selected(start)?;
        let body = self.content(start)?;
        let change = replacement.replace("\r\n", "\n");
        if change.is_empty()
            || change.ends_with('\n')
            || change.len() > 32_768
            || change.contains('\r')
            || change == body
        {
            return Err(TextError::InvalidText);
        }
        if self.markdown && !change.lines().all(plain) {
            return Err(TextError::ProtectedText);
        }
        if !self.markdown && change.contains('\n') {
            return Err(TextError::InvalidText);
        }
        let range = picked.range.clone();
        let old = &self.text[range.clone()];
        let mut lines = old.split_inclusive('\n');
        let mut block = String::new();
        let default_crlf = self.text[range.start..]
            .find('\n')
            .is_some_and(|at| self.text[range.start..range.start + at].ends_with('\r'));
        let mut crlf = default_crlf;
        for (i, line) in change.split('\n').enumerate() {
            if i > 0 {
                block.push_str(if crlf { "\r\n" } else { "\n" })
            }
            block.push_str(line);
            if let Some(before) = lines.next().filter(|l| l.ends_with('\n')) {
                crlf = before.ends_with("\r\n")
            }
        }
        let mut updated = self.text.clone();
        updated.replace_range(range, &block);
        let bytes = encode(&updated, self.charset, self.bom)?;
        let after = preview_text(&bytes, self.charset, self.markdown)?;
        if after.content(start)? != change
            || after.text != updated
            || after.protected != self.protected
            || after.passages.len() != self.passages.len()
        {
            return Err(TextError::Conflict);
        }
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests;
