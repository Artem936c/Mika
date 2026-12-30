//! A citation identifies an excerpt in one revision, never a permanent right
//! to read that file. Paths and file versions stay native.
use crate::{document_scope::DocumentScope, work_order::Stamp};
use std::{
    fmt,
    path::{Path, PathBuf},
};

#[derive(Clone, PartialEq, Eq)]
pub struct Anchor {
    stamp: Stamp,
    selection: u64,
    file: PathBuf,
    version: String,
    piece: usize,
    at: String,
}
impl fmt::Debug for Anchor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Anchor")
            .field("piece", &self.piece)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Conflict {
    Different,
    Expired,
    Changed,
}

impl Anchor {
    pub fn new(
        scope: &DocumentScope,
        file: &Path,
        version: &str,
        piece: usize,
        at: &str,
    ) -> Result<Self, Conflict> {
        if scope.role(file).is_none() {
            return Err(Conflict::Expired);
        }
        if version.len() != 64
            || !version.bytes().all(|c| c.is_ascii_hexdigit())
            || at.is_empty()
            || at.len() > 1024
            || at.chars().any(char::is_control)
        {
            return Err(Conflict::Different);
        }
        Ok(Self {
            stamp: scope.stamp(),
            selection: scope.id(),
            file: file.into(),
            version: version.to_string(),
            piece,
            at: at.to_string(),
        })
    }
    pub fn selected(&self, scope: &DocumentScope) -> bool {
        self.stamp == scope.stamp()
            && self.selection == scope.id()
            && scope.role(&self.file).is_some()
    }
    pub fn matches_path(&self, file: &Path) -> bool {
        self.file == file
    }
}

/// The caller must obtain `version` by reading the selected file again.
pub fn locate_evidence<'a>(
    scope: &DocumentScope,
    anchor: &'a Anchor,
    file: &Path,
    version: &str,
) -> Result<(usize, &'a str), Conflict> {
    if !anchor.selected(scope) {
        return Err(Conflict::Expired);
    }
    if !anchor.matches_path(file) {
        return Err(Conflict::Different);
    }
    if anchor.version != version {
        return Err(Conflict::Changed);
    }
    Ok((anchor.piece, &anchor.at))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    Quote,
    Calculation {
        unit: String,
        period: String,
        rule: String,
    },
    Correction,
    Inference,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    origin: Origin,
    inputs: Vec<Anchor>,
}
impl Finding {
    pub fn quote(point: Anchor) -> Self {
        Self {
            origin: Origin::Quote,
            inputs: vec![point],
        }
    }
    pub fn correction(previous: Anchor) -> Self {
        Self {
            origin: Origin::Correction,
            inputs: vec![previous],
        }
    }
    pub fn inference(scope: &DocumentScope, inputs: Vec<Anchor>) -> Result<Self, Conflict> {
        Self::many(scope, Origin::Inference, inputs)
    }
    pub fn derive(
        scope: &DocumentScope,
        unit: &str,
        period: &str,
        rule: &str,
        inputs: Vec<Anchor>,
    ) -> Result<Self, Conflict> {
        if [unit, period, rule]
            .iter()
            .any(|s| s.trim().is_empty() || s.len() > 256 || s.chars().any(char::is_control))
        {
            return Err(Conflict::Different);
        }
        Self::many(
            scope,
            Origin::Calculation {
                unit: unit.into(),
                period: period.into(),
                rule: rule.into(),
            },
            inputs,
        )
    }
    fn many(scope: &DocumentScope, origin: Origin, inputs: Vec<Anchor>) -> Result<Self, Conflict> {
        if inputs.is_empty() || inputs.len() > 256 {
            return Err(Conflict::Different);
        }
        for (i, input) in inputs.iter().enumerate() {
            if !input.selected(scope) {
                return Err(Conflict::Expired);
            }
            if inputs[..i].contains(input) {
                return Err(Conflict::Different);
            }
        }
        Ok(Self { origin, inputs })
    }
    pub fn origin(&self) -> &Origin {
        &self.origin
    }
    pub fn sources(&self) -> &[Anchor] {
        &self.inputs
    }
}

/// Half-open rectangles. Original coordinates can be negative on a second
/// monitor. Round both outside edges outwards, never beyond the capture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Crop {
    pub pixels: [u32; 2],
    pub original: [i32; 4],
}
impl Crop {
    pub fn locate(self, region: [u32; 4]) -> Option<[i32; 4]> {
        let mut out = [0; 4];
        for axis in 0..2 {
            let extent = u64::from(self.pixels[axis]);
            let start = self.original[axis];
            let end = self.original[axis + 2];
            let a = u64::from(region[axis]);
            let b = u64::from(region[axis + 2]);
            if a >= b || b > extent || end <= start {
                return None;
            }
            let length = u64::from(end.abs_diff(start));
            out[axis] = (i64::from(start) + (length * a / extent) as i64) as i32;
            out[axis + 2] = (i64::from(start) + (length * b).div_ceil(extent) as i64) as i32;
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests;
