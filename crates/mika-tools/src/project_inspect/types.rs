//! Closed TypeScript source map. A target-only result still has to account for
//! the complete project input that was used to resolve its local imports.
use super::*;

#[derive(Debug, Clone, Serialize)]
pub struct TypeCheck {
    pub compiler: String,
    pub map_sha256: String,
    pub after_sha256: Option<String>,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Receipt {
    pub compiler: String,
    pub mapped: usize,
    pub map_sha256: String,
}

fn map(files: &[Source]) -> Result<String, Reason> {
    let mut rows: Vec<_> = files
        .iter()
        .map(|f| (f.meta.id, &f.meta.path, digest(f.text.as_bytes())))
        .collect();
    rows.sort_unstable_by_key(|row| row.0);
    let data = serde_json::to_vec(&rows).map_err(|_| Reason::Unreadable)?;
    Ok(digest(&data))
}

impl Prepared {
    pub(super) fn refresh_types(&mut self) -> Result<(), Reason> {
        if let Some(check) = &mut self.plan.types {
            check.map_sha256 = map(&self.before)?;
            check.after_sha256 = (!self.after.is_empty())
                .then(|| map(&self.after))
                .transpose()?;
        }
        Ok(())
    }

    pub(super) fn typed_input(
        &self,
        phase: Phase,
        selected: &[&Source],
        check: &TypeCheck,
    ) -> Result<(Vec<u8>, Receipt), Verdict> {
        #[derive(Serialize)]
        struct Unit<'a> {
            id: usize,
            path: &'a str,
            source: &'a str,
        }
        #[derive(Serialize)]
        struct Input<'a> {
            version: &'a str,
            compiler: &'a str,
            audit: bool,
            selected: Vec<usize>,
            files: Vec<Unit<'a>>,
        }
        let audit = phase == Phase::Audit;
        let original = self.plan.action == Action::Scan || phase == Phase::Before;
        let (input, expected) = if original {
            (&self.before, &check.map_sha256)
        } else {
            (
                &self.after,
                check.after_sha256.as_ref().ok_or(Verdict::Incomplete)?,
            )
        };
        let mut files: Vec<_> = input
            .iter()
            .map(|file| Unit {
                id: file.meta.id,
                path: &file.meta.path,
                source: &file.text,
            })
            .collect();
        if audit {
            files.reverse();
        }
        let packet = Input {
            compiler: &check.compiler,
            version: self.version(phase),
            audit,
            selected: selected.iter().map(|f| f.meta.id).collect(),
            files,
        };
        let bytes = serde_json::to_vec(&packet).map_err(|_| Verdict::Runtime)?;
        Ok((
            bytes,
            Receipt {
                compiler: check.compiler.clone(),
                mapped: input.len(),
                map_sha256: expected.clone(),
            },
        ))
    }
}

fn identifier(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 100
        && text.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && text.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
        && !matches!(text, "prototype" | "constructor" | "__proto__")
}

fn transposition(before: &str, after: &str) -> bool {
    if before.len() != after.len() {
        return false;
    }
    let a = before.as_bytes();
    let b = after.as_bytes();
    let Some(i) = a.iter().zip(b).position(|(x, y)| x != y) else {
        return false;
    };
    i + 1 < a.len() && a[i] == b[i + 1] && a[i + 1] == b[i] && a[i + 2..] == b[i + 2..]
}

/// A compiler suggestion alone is insufficient. Only allow swapping adjacent
/// letters in a direct, non-call property read at the exact reported column.
pub(super) fn property(line: &str, error: &Diagnostic) -> Option<String> {
    if error.code != "TS2551" {
        return None;
    }
    let (previous, rest) = error
        .message
        .strip_prefix("Property '")?
        .split_once("' does not exist on type '")?;
    let (object, next) = rest.split_once("'. Did you mean '")?;
    let next = next.strip_suffix("'?")?;
    if !identifier(previous)
        || !identifier(object)
        || !identifier(next)
        || !transposition(previous, next)
    {
        return None;
    }
    let code = line.trim_end();
    let value = code.strip_suffix(';').unwrap_or(code);
    let head = value.trim_start().strip_prefix("return ")?;
    let (receiver, property) = head.split_once('.')?;
    if !identifier(receiver) || property != previous {
        return None;
    }
    let start = value.len() - previous.len();
    if error.column != Some(line[..start].encode_utf16().count() + 1) {
        return None;
    }
    Some(format!("{}{next}{}", &line[..start], &line[value.len()..]))
}
