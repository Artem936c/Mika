use super::*;
use crate::{
    report_content::fits,
    text_document::{decode, Charset},
};

impl Edition {
    pub(super) fn read(data: &[u8], kind: Kind) -> Result<Self> {
        if data.len() > kind.limit() as usize {
            return Err(Error::Limit);
        }
        let (rows, body, other) = match kind {
            Kind::Text => {
                let (s, bom) = decode(data, Charset::Utf8).map_err(|_| Error::Unsupported)?;
                let mut rows = Vec::new();
                let mut offset = if bom { 3 } else { 0 };
                for (i, line) in s.split_inclusive('\n').enumerate() {
                    let start = offset;
                    offset += line.len();
                    if i >= 5000 {
                        return Err(Error::Limit);
                    }
                    let line = line
                        .strip_suffix("\r\n")
                        .unwrap_or_else(|| line.trim_end_matches('\n'));
                    if line.contains('\r') {
                        return Err(Error::Unsupported);
                    }
                    if line.trim().is_empty() {
                        continue;
                    }
                    if !fits(line.trim(), 4000) || line.len() > 16_000 {
                        return Err(Error::Unsupported);
                    }
                    rows.push(Row {
                        index: i + 1,
                        text: line.into(),
                        range: start..start + line.len(),
                        style: None,
                    });
                }
                (rows, data.to_vec(), Parts::new())
            }
            Kind::Word => {
                let mut parts = word::open(data).map_err(|_| Error::Unsupported)?;
                let editable = word::eligible(&parts).map_err(|_| Error::Unsupported)?;
                let body = parts.remove(word::MAIN).ok_or(Error::Unsupported)?;
                let mut ranges = style::ranges(&body)?;
                let rows = editable
                    .into_iter()
                    .map(|row| {
                        let style = ranges.remove(&row.range.start).and_then(|range| {
                            Some((Format::parse(body.get(range.clone())?)?, range))
                        });
                        Row {
                            index: row.index,
                            text: row.text,
                            range: row.range,
                            style,
                        }
                    })
                    .collect();
                (rows, body, parts)
            }
        };
        if rows.is_empty() {
            return Err(Error::Unsupported);
        }
        Ok(Self {
            kind,
            other,
            body,
            rows,
        })
    }

    /// Compare every byte outside text slots and supported run properties.
    /// This includes whitespace, comments, and unchecked table cells.
    pub(super) fn surroundings(&self) -> Vec<&[u8]> {
        let mut offset = 0;
        let mut remaining = Vec::new();
        for row in &self.rows {
            if let Some((_, range)) = &row.style {
                remaining.push(&self.body[offset..range.start]);
                offset = range.end;
            }
            remaining.push(&self.body[offset..row.range.start]);
            offset = row.range.end;
        }
        remaining.push(&self.body[offset..]);
        remaining
    }

    pub(super) fn apply(&self, mut changes: Vec<(Range<usize>, String)>) -> Result<Vec<u8>> {
        changes.sort_by_key(|(r, _)| r.start);
        let mut bytes = Vec::new();
        let mut from = 0;
        for (range, text) in changes {
            bytes.extend_from_slice(self.body.get(from..range.start).ok_or(Error::Check)?);
            bytes.extend_from_slice(text.as_bytes());
            from = range.end;
        }
        bytes.extend_from_slice(self.body.get(from..).ok_or(Error::Check)?);
        match self.kind {
            Kind::Text => Ok(bytes),
            Kind::Word => {
                let mut parts = self.other.clone();
                parts.insert(word::MAIN.into(), bytes);
                office_package::write(&parts).ok_or(Error::Check)
            }
        }
    }
}
