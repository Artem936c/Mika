use super::*;

fn body(document: &Object) -> Result<String> {
    let content = document.object("Content")?;
    let len = content.size("End")?;
    if len > MAX_TEXT {
        return Err(Error::TooLarge);
    }
    let text = content.text("Text")?;
    if content.size("Start")? != 0 || text.encode_utf16().count() != len {
        return Err(Error::Unsupported);
    }
    Ok(text)
}

pub(super) fn read(window: &Object, document: &Object) -> Result<Body> {
    let range = window.object("Selection")?.object("Range")?;
    document.same(&range.object("Document")?)?;
    // wdMainTextStory. A header selection must not be mistaken for
    // the same offsets in the main document.
    editable(range.int("StoryType")? == 1)?;
    let text = body(document)?;
    let selection = selected(&text, &range, range.size("Start")?, range.size("End")?)?;
    Ok(Body {
        element: window.id(),
        text,
        selection,
    })
}

pub(super) fn range(document: &Object, span: Span) -> Result<(Object, Seal)> {
    let text = body(document)?;
    let expected = span.slice(&text).ok_or(Error::Selection)?;
    let range = document.call("Range", &[span.start, span.end])?;
    document.same(&range.object("Document")?)?;
    if range.size("Start")? != span.start
        || range.size("End")? != span.end
        || range.text("Text")? != expected
    {
        return Err(Error::Manual);
    }
    editable(range.int("StoryType")? == 1 && range.count("Paragraphs")? == 1)?;
    for name in [
        "Fields",
        "Footnotes",
        "Endnotes",
        "Hyperlinks",
        "Tables",
        "InlineShapes",
        "Comments",
        "Bookmarks",
        "ContentControls",
    ] {
        editable(range.count(name)? == 0)?;
    }
    let font = range.object("Font")?;
    editable(!font.flag("Hidden")?)?;
    let mut attributes = appearance(&font, App::Word)?;
    for name in [
        "Sections",
        "Comments",
        "Footnotes",
        "Endnotes",
        "Bookmarks",
        "Fields",
        "Tables",
        "InlineShapes",
        "Shapes",
        "Hyperlinks",
        "ContentControls",
    ] {
        attributes.push(document.count(name)?.to_string());
    }
    let paragraph = 1 + text
        .encode_utf16()
        .take(span.start)
        .filter(|c| *c == 13)
        .count();
    Ok((
        range,
        Seal {
            place: Place::Paragraph { paragraph },
            attributes,
        },
    ))
}
