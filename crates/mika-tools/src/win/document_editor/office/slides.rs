use super::*;

pub(super) struct Shape {
    slide: Object,
    shape: Object,
    slide_id: usize,
    id: usize,
}
fn selection(window: &Object) -> Result<(Object, Option<Object>)> {
    let selection = window.object("Selection")?;
    match selection.int("Type")? {
        3 => {
            let range = selection.object("TextRange")?;
            let shape = range.object("Parent")?.object("Parent")?;
            Ok((shape, Some(range)))
        }
        2 => {
            let shapes = selection.object("ShapeRange")?;
            if shapes.size("Count")? != 1 {
                return Err(Error::Selection);
            }
            Ok((shapes.call("Item", &[1])?, None))
        }
        _ => Err(Error::Selection),
    }
}
fn no_actions(object: &Object) -> Result<()> {
    let settings = object.object("ActionSettings")?;
    for index in [1, 2] {
        editable(settings.call("Item", &[index])?.int("Action")? == 0)?;
    }
    Ok(())
}
impl Shape {
    pub(super) fn pin(window: &Object) -> Result<Self> {
        let (shape, text) = selection(window)?;
        if text.is_none() {
            return Err(Error::Selection);
        }
        let slide = window.object("View")?.object("Slide")?;
        slide.same(&shape.object("Parent")?)?;
        Ok(Self {
            slide_id: slide.size("SlideID")?,
            id: shape.size("Id")?,
            slide,
            shape,
        })
    }
    fn current(&self, window: &Object) -> Result<(Object, String, Option<Object>)> {
        let slide = window.object("View")?.object("Slide")?;
        self.slide.same(&slide)?;
        let (shape, selection) = selection(window)?;
        self.shape.same(&shape)?;
        slide.same(&shape.object("Parent")?)?;
        if slide.size("SlideID")? != self.slide_id || shape.size("Id")? != self.id {
            return Err(Error::Unavailable);
        }
        editable(
            matches!(shape.int("Type")?, 1 | 14 | 17)
                && shape.flag("HasTextFrame")?
                && shape.flag("Visible")?,
        )?;
        let whole = shape.object("TextFrame")?.object("TextRange")?;
        let len = whole.size("Length")?;
        if len > MAX_TEXT {
            return Err(Error::TooLarge);
        }
        let text = whole.text("Text")?;
        if len != text.encode_utf16().count() {
            return Err(Error::Unsupported);
        }
        Ok((whole, text, selection))
    }
    pub(super) fn read(&self, window: &Object) -> Result<Body> {
        let (_, text, selection) = self.current(window)?;
        let selection = if let Some(part) = selection {
            let start = part.size("Start")?.checked_sub(1).ok_or(Error::Selection)?;
            selected(&text, &part, start, start + part.size("Length")?)?
        } else {
            None
        };
        Ok(Body {
            element: self.shape.id(),
            text,
            selection,
        })
    }
    pub(super) fn range(&self, window: &Object, span: Span) -> Result<(Object, Seal)> {
        let (whole, text, _) = self.current(window)?;
        let expected = span.slice(&text).ok_or(Error::Selection)?;
        let range = whole.call("Characters", &[span.start + 1, span.end - span.start])?;
        if range.size("Start")? != span.start + 1 || range.text("Text")? != expected {
            return Err(Error::Manual);
        }
        no_actions(&self.shape)?;
        no_actions(&range)?;
        let mut attributes = appearance(&range.object("Font")?, App::PowerPoint)?;
        attributes.push(self.slide.count("Shapes")?.to_string());
        attributes.push(self.slide.count("Comments")?.to_string());
        Ok((
            range,
            Seal {
                place: Place::Shape {
                    slide: self.slide.size("SlideIndex")?,
                    shape: self.id,
                },
                attributes,
            },
        ))
    }
}
