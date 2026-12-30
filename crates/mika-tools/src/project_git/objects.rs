//! Git file-format operations only. Every edited path must resolve through
//! the requested parent tree. Unrelated objects retain their exact IDs/modes.
use super::*;
use flate2::{write::ZlibEncoder, Compression};
use std::collections::{BTreeMap, BTreeSet};

struct Node {
    mode: String,
    id: String,
}

type Entries = BTreeMap<String, Node>;
type Changes = BTreeMap<String, String>;

pub(super) struct Object {
    pub(super) id: String,
    kind: &'static str,
    body: Vec<u8>,
}

fn raw(kind: &str, body: &[u8]) -> Vec<u8> {
    let mut data = format!("{kind} {}\0", body.len()).into_bytes();
    data.extend_from_slice(body);
    data
}

impl Object {
    fn build(kind: &'static str, body: Vec<u8>, width: usize) -> Self {
        let id = git::hex(&git::object_digest(&raw(kind, &body), width));
        Self { id, kind, body }
    }

    pub(super) fn save(&self, base: &Base) -> Result<(), Reason> {
        let target = base.file(&format!("objects/{}/{}", &self.id[..2], &self.id[2..]))?;
        if git::missing(&target, &base.scope, &base.root) {
            let parent = target.parent().ok_or(Reason::Outside)?;
            base.ensure_dir(parent)?;
            let mut z = ZlibEncoder::new(Vec::new(), Compression::default());
            z.write_all(&raw(self.kind, &self.body))
                .map_err(|_| Reason::CopyFailed)?;
            let bytes = z.finish().map_err(|_| Reason::CopyFailed)?;
            write::replace(&target, None, &bytes)?;
        }
        if base.raw(&self.id, self.kind)? != self.body {
            return Err(Reason::Unconfirmed);
        }
        Ok(())
    }
}

fn parse(raw: &[u8], width: usize) -> Result<Entries, Reason> {
    let mut data = raw;
    let mut map = Entries::new();
    let mut folded = BTreeSet::new();
    let mut previous = String::new();
    while !data.is_empty() {
        let end = data
            .iter()
            .position(|x| *x == 0)
            .ok_or(Reason::Unsupported)?;
        let fields = std::str::from_utf8(&data[..end]).map_err(|_| Reason::Unsupported)?;
        let (mode, name) = fields.split_once(' ').ok_or(Reason::Unsupported)?;
        if !matches!(mode, "40000" | "100644" | "100755" | "120000" | "160000")
            || name.is_empty()
            || name.contains('/')
            || matches!(name, "." | "..")
            || name.eq_ignore_ascii_case(".git")
            || !folded.insert(name.to_lowercase())
        {
            return Err(Reason::Unsupported);
        }
        let key = sort_key(name, mode);
        if key <= previous {
            return Err(Reason::Unsupported);
        }
        previous = key;
        let rest = data.get(end + 1..).ok_or(Reason::Unsupported)?;
        let (bytes, remaining) = rest.split_at_checked(width).ok_or(Reason::Unsupported)?;
        map.insert(
            name.to_string(),
            Node {
                mode: mode.to_owned(),
                id: git::hex(bytes),
            },
        );
        data = remaining;
        if map.len() > 25_000 {
            return Err(Reason::Limit);
        }
    }
    Ok(map)
}

fn sort_key(name: &str, mode: &str) -> String {
    if mode == "40000" {
        format!("{name}/")
    } else {
        name.to_owned()
    }
}

fn serialize(entries: Entries, width: usize) -> Result<Vec<u8>, Reason> {
    let mut sorted = entries.into_iter().collect::<Vec<_>>();
    sorted.sort_by_cached_key(|(name, node)| sort_key(name, &node.mode));
    let mut data = vec![];
    for (name, node) in sorted {
        if node.id.len() != 2 * width || !node.id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(Reason::Unsupported);
        }
        data.extend_from_slice(format!("{} {name}\0", node.mode).as_bytes());
        for pair in node.id.as_bytes().as_chunks::<2>().0 {
            let text = std::str::from_utf8(pair).map_err(|_| Reason::Unsupported)?;
            data.push(u8::from_str_radix(text, 16).map_err(|_| Reason::Unsupported)?);
        }
    }
    Ok(data)
}

impl Base {
    fn width(&self) -> usize {
        self.head.len() / 2
    }
    pub(super) fn raw(&self, id: &str, kind: &str) -> Result<Vec<u8>, Reason> {
        if id.len() != self.head.len() {
            return Err(Reason::Changed);
        }
        git::object_bytes(&self.scope, &self.root, id, kind).ok_or(Reason::Unreadable)
    }
    pub(super) fn commit_tree(&self, id: &str) -> Result<String, Reason> {
        let bytes = self.raw(id, "commit")?;
        let tree = bytes
            .split(|b| *b == b'\n')
            .next()
            .and_then(|line| line.strip_prefix(b"tree "))
            .and_then(|s| std::str::from_utf8(s).ok())
            .ok_or(Reason::Unsupported)?;
        if tree.len() != self.head.len() || !tree.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(Reason::Unsupported);
        }
        Ok(tree.to_owned())
    }

    pub(crate) fn read_at(&self, tree: &str, relative: &str) -> Result<Option<Vec<u8>>, Reason> {
        write::target(&self.scope, self.root_id, relative)?;
        let mut id = tree.to_string();
        let mut parts = relative.split('/').peekable();
        while let Some(name) = parts.next() {
            let mut nodes = parse(&self.raw(&id, "tree")?, self.width())?;
            if let Some(node) = nodes.remove(name) {
                if parts.peek().is_none() {
                    if !matches!(node.mode.as_str(), "100644" | "100755") {
                        return Err(Reason::Linked);
                    }
                    let bytes = self.raw(&node.id, "blob")?;
                    if bytes.len() > MAX_SOURCE {
                        return Err(Reason::TooLarge);
                    }
                    filters::inspect(&bytes)?;
                    return Ok(Some(bytes));
                }
                if node.mode != "40000" {
                    return Err(Reason::Linked);
                }
                id = node.id;
            } else if parts.peek().is_none() && !nodes.keys().any(|n| n.eq_ignore_ascii_case(name))
            {
                return Ok(None);
            } else {
                return Err(Reason::Conflict);
            }
        }
        Err(Reason::Outside)
    }

    pub(crate) fn read(&self, relative: &str) -> Result<Option<Vec<u8>>, Reason> {
        self.read_at(&self.tree, relative)
    }

    fn rewrite(
        &self,
        id: &str,
        changes: Changes,
        objects: &mut Vec<Object>,
        depth: usize,
    ) -> Result<String, Reason> {
        if depth > 24 || changes.is_empty() {
            return Err(Reason::Limit);
        }
        let mut entries = parse(&self.raw(id, "tree")?, self.width())?;
        let mut dirs: BTreeMap<String, Changes> = BTreeMap::new();
        for (path, oid) in changes {
            if let Some((dir, file)) = path.split_once('/') {
                dirs.entry(dir.into()).or_default().insert(file.into(), oid);
            } else {
                let entry = entries.entry(path).or_insert(Node {
                    mode: "100644".into(),
                    id: String::new(),
                });
                if !matches!(entry.mode.as_str(), "100644" | "100755") {
                    return Err(Reason::Linked);
                }
                entry.id = oid;
            }
        }
        for (dir, updates) in dirs {
            let node = entries
                .get_mut(&dir)
                .filter(|n| n.mode == "40000")
                .ok_or(Reason::Conflict)?;
            node.id = self.rewrite(&node.id, updates, objects, depth + 1)?;
        }
        let tree = Object::build("tree", serialize(entries, self.width())?, self.width());
        let result = tree.id.clone();
        objects.push(tree);
        Ok(result)
    }

    pub(super) fn build(
        &self,
        edits: &[Edit],
        message: &str,
    ) -> Result<(Vec<Object>, String, String), Reason> {
        if edits.is_empty() || edits.len() > 16 {
            return Err(Reason::Unapproved);
        }
        let mut objects = vec![];
        let mut changes = Changes::new();
        let mut names = BTreeSet::new();
        for edit in edits {
            if edit.after.len() > MAX_SOURCE
                || !names.insert(edit.path.to_lowercase())
                || edit.before.as_deref() == Some(&edit.after)
                || self.read(&edit.path)? != edit.before
            {
                return Err(Reason::Changed);
            }
            filters::inspect(&edit.after)?;
            let blob = Object::build("blob", edit.after.clone(), self.width());
            changes.insert(edit.path.clone(), blob.id.clone());
            objects.push(blob);
        }
        let next = self.rewrite(&self.tree, changes, &mut objects, 0)?;
        if next == self.tree {
            return Err(Reason::Conflict);
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| Reason::Unsupported)?
            .as_secs();
        let identity = format!("{AUTHOR} {now} +0000");
        let body = format!(
            "tree {next}\nparent {}\nauthor {identity}\ncommitter {identity}\n\n{message}\n",
            self.head
        );
        let commit = Object::build("commit", body.into_bytes(), self.width());
        let id = commit.id.clone();
        objects.push(commit);
        Ok((objects, next, id))
    }
}
