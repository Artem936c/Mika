use super::*;

pub(super) fn extract(
    kind: Format,
    bytes: &[u8],
    limits: Limits,
    scope: Option<DocumentScope>,
) -> Result<Visible, Skip> {
    let mut visible = Visible::default();
    match kind {
        Format::Docx | Format::Xlsx | Format::Pptx => return office::parse(kind, bytes, limits),
        Format::Pdf | Format::Image => {
            use crate::{
                page_layout::{snapshot, Status, TextLayer},
                papers::Error,
            };
            let order = mika_core::work_order::current();
            let scan = snapshot(
                bytes.to_vec(),
                kind == Format::Pdf,
                limits.pages,
                move || {
                    scope.as_ref().is_none_or(DocumentScope::active)
                        && order.as_ref().is_none_or(|o| o.is_live())
                },
            )
            .map_err(|e| match e {
                Error::Stopped => Skip::Revoked,
                Error::PdfProtected => Skip::Protected,
                Error::Many => Skip::UnitLimit,
                _ => Skip::Unreadable,
            })?;
            if scan.total > scan.pages.len() as u32 {
                visible.skip(Skip::PageLimit);
            }
            for page in &scan.pages {
                let n = page.number;
                let label = format!("стр. {n}");
                let from = visible.pieces.len();
                let skipped = match page.status {
                    Status::Read
                        if page.rows.iter().any(|row| !row.ready())
                            || !matches!(page.layer, TextLayer::None | TextLayer::Verified) =>
                    {
                        Some(Skip::NeedsReview)
                    }
                    Status::Read => None,
                    Status::Blank => Some(Skip::NoText),
                    Status::NoLanguage => Some(Skip::NoOcr),
                    Status::Limit => Some(Skip::UnitLimit),
                    _ => Some(Skip::Unreadable),
                };
                // Only the visual reading or a matching PDF layer can enter a
                // general-purpose excerpt. Keep the full review task-local.
                let complete = page.status != Status::Read
                    || visible.add(label.clone(), page.text.clone(), limits);
                visible.part(label, from, skipped);
                visible.page(n, from, "\n");
                if !complete {
                    break;
                }
            }
            visible.scan = Some(scan);
        }
        Format::NeedsImport => return Err(Skip::NeedsImport),
        _ => {
            let mut body = crate::docs::plain_text(bytes).ok_or(Skip::Unreadable)?;
            if kind == Format::Html {
                body = crate::docs::html_text(&body);
            }
            for (i, line) in body.lines().enumerate() {
                if !visible.add(format!("строка {}", i + 1), line.to_string(), limits) {
                    break;
                }
            }
            visible.part("текст".into(), 0, None);
            if visible.skips.is_empty() {
                visible.pages.push((0, body));
            } else {
                visible.page(0, 0, "\n");
            }
        }
    }
    Ok(visible)
}
