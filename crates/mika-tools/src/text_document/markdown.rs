//! Select complete top-level paragraphs only. The parser is never used to
//! reserialize Markdown. Its byte ranges identify the editable source spans.
use super::{plain, Passage, Result, TextError};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

pub(super) fn passages(text: &str, lines: &[usize]) -> Result<Vec<Passage>> {
    let mut out = Vec::new();
    let mut heading = String::new();
    let mut depth = 0usize;
    let mut eligible = None;
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
        | Options::ENABLE_PLUSES_DELIMITED_METADATA_BLOCKS
        | Options::ENABLE_MATH
        | Options::ENABLE_GFM
        | Options::ENABLE_DEFINITION_LIST;
    for (event, span) in Parser::new_ext(text, options).into_offset_iter() {
        match event {
            Event::Start(tag) => {
                if depth == 0 && matches!(tag, Tag::Heading { .. }) {
                    heading = text[span.clone()]
                        .lines()
                        .next()
                        .unwrap_or_default()
                        .trim()
                        .trim_matches('#')
                        .trim()
                        .chars()
                        .take(120)
                        .collect();
                }
                eligible = (depth == 0 && matches!(tag, Tag::Paragraph)).then_some(span);
                depth += 1;
                if depth > 128 {
                    return Err(TextError::TooLarge);
                }
            }
            Event::End(tag) => {
                depth = depth.saturating_sub(1);
                let Some(span) = eligible
                    .take()
                    .filter(|_| depth == 0 && tag == TagEnd::Paragraph)
                else {
                    continue;
                };
                let start = lines.partition_point(|&at| at <= span.start);
                let left = lines[start - 1];
                let body = text[left..span.end].trim_end_matches(['\r', '\n']);
                let right = left + body.len();
                if body.is_empty()
                    || !body.lines().all(plain)
                    || !text[right..].starts_with(['\r', '\n']) && right != text.len()
                {
                    continue;
                }
                if out.len() >= 5000 {
                    return Err(TextError::TooLarge);
                }
                out.push(Passage {
                    start,
                    end: lines.partition_point(|&at| at < right),
                    heading: heading.clone(),
                    range: left..right,
                    sample: body
                        .lines()
                        .next()
                        .unwrap_or_default()
                        .trim()
                        .chars()
                        .take(100)
                        .collect(),
                });
            }
            Event::Text(_) | Event::SoftBreak => {}
            _ => eligible = None,
        }
    }
    Ok(out)
}
