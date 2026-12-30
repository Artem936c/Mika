//! Inspection reads only commits and trees. The transfer planner can also
//! request a selected blob. No aliases, config, network or object alternates.
use super::*;
use flate2::read::ZlibDecoder;
use std::io::Read;

struct Objects<'a> {
    root: &'a Path,
    scope: &'a ProjectScope,
    width: usize,
    budget: usize,
    remaining: usize,
    packs: Option<pack::Packs>,
}

impl Objects<'_> {
    fn object(&mut self, id: &str, kind: &str) -> Option<Vec<u8>> {
        if !valid_id(id, self.width) {
            return None;
        }
        self.remaining = self.remaining.checked_sub(1)?;
        let relative = format!("objects/{}/{}", &id[..2], &id[2..]);
        let Some(bytes) = metadata_bytes(self.scope, self.root, &relative, 2 * 1024 * 1024) else {
            if !missing(
                &self.root.join(".git").join(&relative),
                self.scope,
                self.root,
            ) {
                return None;
            }
            if self.packs.is_none() {
                self.packs = Some(pack::Packs::open(self.scope, self.root, self.width)?);
            }
            return self
                .packs
                .as_mut()?
                .read(self.scope, id, kind, &mut self.budget);
        };
        let mut object = Vec::new();
        ZlibDecoder::new(bytes.as_slice())
            .take(self.budget.min(4 * 1024 * 1024) as u64 + 1)
            .read_to_end(&mut object)
            .ok()?;
        self.budget = self.budget.checked_sub(object.len())?;
        if hex(&object_digest(&object, self.width)) != id {
            return None;
        }
        let (header, data) = split(&object, 0)?;
        let header = std::str::from_utf8(header).ok()?;
        if header != format!("{kind} {}", data.len()) {
            return None;
        }
        Some(data.to_vec())
    }

    fn walk(&mut self, id: &str, dir: &str, depth: usize, entries: &mut Entries) -> Option<()> {
        if depth > MAX_DEPTH || dir.len() > 4096 {
            return None;
        }
        let tree = self.object(id, "tree")?;
        let mut data = tree.as_slice();
        while !data.is_empty() {
            if entries.len() >= MAX_ENTRIES || !self.scope.active() {
                return None;
            }
            let (meta, rest) = split(data, 0)?;
            let (mode, component) = std::str::from_utf8(meta).ok()?.split_once(' ')?;
            if !valid_name(component) || component.contains('/') {
                return None;
            }
            let name = format!("{dir}{component}");
            let oid = hex(rest.get(..self.width)?);
            data = rest.get(self.width..)?;
            self.budget = self.budget.checked_sub(name.len())?;
            match mode {
                "40000" => self.walk(&oid, &format!("{name}/"), depth + 1, entries)?,
                "100644" | "100755" => {
                    if entries.insert(name, oid).is_some() {
                        return None;
                    }
                }
                "120000" | "160000" => {}
                _ => return None,
            }
        }
        Some(())
    }
}

fn split(bytes: &[u8], separator: u8) -> Option<(&[u8], &[u8])> {
    let pos = bytes.iter().position(|c| *c == separator)?;
    Some((&bytes[..pos], &bytes[pos + 1..]))
}

pub(super) fn head_files(scope: &ProjectScope, root: &Path, commit: &str) -> Option<Entries> {
    let mut objects = Objects {
        scope,
        root,
        width: commit.len() / 2,
        budget: 24 * 1024 * 1024,
        remaining: 4096,
        packs: None,
    };
    let raw = objects.object(commit, "commit")?;
    let (first, _) = split(&raw, b'\n')?;
    let id = std::str::from_utf8(first).ok()?.strip_prefix("tree ")?;
    let mut files = Entries::new();
    objects.walk(id, "", 0, &mut files)?;
    Some(files)
}

/// A bounded local object for a transfer, distinct from directory inspection.
pub(crate) fn object_bytes(
    scope: &ProjectScope,
    root: &Path,
    id: &str,
    kind: &str,
) -> Option<Vec<u8>> {
    if !matches!(kind, "tree" | "commit" | "blob") {
        return None;
    }
    Objects {
        scope,
        root,
        width: id.len() / 2,
        budget: 8 * 1024 * 1024,
        remaining: 1,
        packs: None,
    }
    .object(id, kind)
}
