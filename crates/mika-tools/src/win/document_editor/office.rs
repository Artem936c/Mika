//! Use the selected pane's native object model. Never resolve ActiveDocument,
//! an unqualified Selection, an application-wide undo stack, or a disk path.
use super::{dispatch::Object, *};
mod cell;
mod slides;
mod word;

enum Scope {
    Word,
    Cell(cell::Cell),
    Shape(slides::Shape),
}
pub(super) struct Office {
    id: WindowId,
    app: App,
    window: Object,
    document: Object,
    scope: Scope,
}
struct Body {
    element: u64,
    text: String,
    selection: Option<Span>,
}
fn editable(ok: bool) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(Error::Protected)
    }
}
fn tri(flag: Result<bool>) -> State {
    match flag {
        Ok(true) => State::Yes,
        Ok(false) => State::No,
        Err(_) => State::Unknown,
    }
}
fn selected(value: &str, range: &Object, start: usize, end: usize) -> Result<Option<Span>> {
    if start == end {
        return Ok(None);
    }
    let span = Span { start, end };
    let expected = span.slice(value).ok_or(Error::Selection)?;
    if expected != range.text("Text")? {
        return Err(Error::Selection);
    }
    Ok(Some(span))
}
/// Refuse mixed formatting. Verify these same attributes after readback.
fn appearance(font: &Object, app: App) -> Result<Vec<String>> {
    let size = font.number("Size")?;
    let family = font.text("Name")?;
    editable((1.0..=400.0).contains(&size) && !family.trim().is_empty())?;
    let mut values = vec![
        family,
        size.to_string(),
        font.flag("Bold")?.to_string(),
        font.flag("Italic")?.to_string(),
    ];
    if app == App::PowerPoint {
        values.push(font.flag("Underline")?.to_string());
        values.push(font.object("Color")?.int("RGB")?.to_string());
    } else {
        for attr in ["Underline", "Color"] {
            // Excel can expose a color code as a numeric Variant
            // including VT_R8. Reject fractional and mixed values.
            let value = font.number(attr)?;
            editable(
                value.fract() == 0.0
                    && (i32::MIN as f64..=i32::MAX as f64).contains(&value)
                    && (app != App::Word || value != 9_999_999.0),
            )?;
            values.push(value.to_string())
        }
        for attr in ["Strikethrough", "Subscript", "Superscript"] {
            values.push(font.flag(attr)?.to_string())
        }
    }
    Ok(values)
}
impl Office {
    pub(super) fn attach(target: &Target) -> Result<Self> {
        let window = Object::window(target.child)?;
        let (document, scope) = match target.app {
            App::Word => (window.object("Document")?, Scope::Word),
            App::Excel => {
                let cell = cell::Cell::pin(&window)?;
                (cell.book()?, Scope::Cell(cell))
            }
            App::PowerPoint => (
                window.object("Presentation")?,
                Scope::Shape(slides::Shape::pin(&window)?),
            ),
            App::Notepad => return Err(Error::Unsupported),
        };
        let this = Self {
            id: target.window,
            app: target.app,
            window,
            document,
            scope,
        };
        this.check()?;
        Ok(this)
    }
    fn check(&self) -> Result<()> {
        let current = match &self.scope {
            Scope::Word => self.window.object("Document")?,
            Scope::Cell(cell) => cell.book()?,
            Scope::Shape(_) => self.window.object("Presentation")?,
        };
        self.document.same(&current)?;
        editable(!current.flag("ReadOnly")? && !current.flag("HasVBProject")?)?;
        if self.app == App::Word {
            editable(
                current.int("ProtectionType")? == -1
                    && !current.flag("TrackRevisions")?
                    && current.count("Revisions")? == 0,
            )?;
        }
        Ok(())
    }
    pub(super) fn read(&self) -> Result<Version> {
        self.check()?;
        let body = match &self.scope {
            Scope::Word => word::read(&self.window, &self.document)?,
            Scope::Cell(cell) => cell.read(&self.window)?,
            Scope::Shape(shape) => shape.read(&self.window)?,
        };
        let modified = tri(self.document.flag("Saved").map(|saved| !saved));
        let autosave = tri(self.document.flag("AutoSaveOn"));
        Ok(Version {
            window: self.id,
            document: self.document.id(),
            element: body.element,
            text: body.text,
            selection: body.selection,
            modified,
            autosave,
        })
    }
    fn range(&self, span: Span) -> Result<(Object, Seal)> {
        self.check()?;
        match &self.scope {
            Scope::Word => word::range(&self.document, span),
            Scope::Cell(cell) => cell.range(&self.window, span),
            Scope::Shape(shape) => shape.range(&self.window, span),
        }
    }
    pub(super) fn inspect(&self, span: Span) -> Result<Seal> {
        Ok(self.range(span)?.1)
    }
    pub(super) fn write(
        &self,
        target: &Target,
        change: &Change,
        authorize: &mut Authorize<'_>,
    ) -> Result<()> {
        let (range, seal) = self.range(change.range)?;
        let writer = range.setter(self.app, &change.after)?;
        let text = range.text(if self.app == App::Excel {
            "Value2"
        } else {
            "Text"
        })?;
        if text != change.before {
            return Err(Error::Manual);
        }
        let now = self.read()?;
        target.check()?;
        authorize(&now, &seal)?;
        writer.set()
    }
}
