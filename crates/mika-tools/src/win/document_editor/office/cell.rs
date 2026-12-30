use super::*;

/// Only a single existing text cell in text format. Do not convert a
/// number, formula, array, merged cell or hyperlink into a plain string.
pub(super) struct Cell {
    sheet: Object,
    row: usize,
    column: usize,
}

fn selection(window: &Object) -> Result<Object> {
    // RangeSelection may point at an old cell when a chart is active.
    let cell = window.object("Selection")?;
    if cell.number("CountLarge")? != 1.0 || cell.count("Areas")? != 1 {
        return Err(Error::Selection);
    }
    Ok(cell)
}

impl Cell {
    pub(super) fn pin(window: &Object) -> Result<Self> {
        let cell = selection(window)?;
        let sheet = window.object("ActiveSheet")?;
        sheet.same(&cell.object("Parent")?)?;
        Ok(Self {
            sheet,
            row: cell.size("Row")?,
            column: cell.size("Column")?,
        })
    }
    pub(super) fn book(&self) -> Result<Object> {
        self.sheet.object("Parent")
    }
    fn current(&self, window: &Object) -> Result<(Object, String)> {
        self.sheet.same(&window.object("ActiveSheet")?)?;
        let cell = selection(window)?;
        self.sheet.same(&cell.object("Parent")?)?;
        if cell.size("Row")? != self.row || cell.size("Column")? != self.column {
            return Err(Error::Selection);
        }
        editable(self.sheet.int("Visible")? == -1 && !self.sheet.flag("ProtectContents")?)?;
        editable(
            !cell.flag("HasFormula")?
                && !cell.flag("HasArray")?
                && !cell.flag("MergeCells")?
                && !cell.object("EntireRow")?.flag("Hidden")?
                && !cell.object("EntireColumn")?.flag("Hidden")?
                && cell.text("NumberFormat")? == "@"
                && cell.count("Hyperlinks")? == 0,
        )?;
        let value = cell.text("Value2")?;
        Ok((cell, value))
    }
    pub(super) fn read(&self, window: &Object) -> Result<Body> {
        let (_, text) = self.current(window)?;
        let range = Span {
            start: 0,
            end: text.encode_utf16().count(),
        };
        Ok(Body {
            element: self.sheet.id(),
            text,
            selection: Some(range),
        })
    }
    pub(super) fn range(&self, window: &Object, span: Span) -> Result<(Object, Seal)> {
        let (cell, text) = self.current(window)?;
        if span.start != 0 || span.end != text.encode_utf16().count() {
            return Err(Error::Selection);
        }
        let mut attributes = appearance(&cell.object("Font")?, App::Excel)?;
        attributes.push(self.sheet.count("Comments")?.to_string());
        attributes.push(self.sheet.count("Shapes")?.to_string());
        Ok((
            cell,
            Seal {
                place: Place::Cell {
                    row: self.row,
                    column: self.column,
                },
                attributes,
            },
        ))
    }
}
