//! Reviewed, dependency-free exercises. A project can only supply a byte
//! match for the source set below. Files outside that set are never staged.
//! In particular no discovered package script or build.rs is executed.
use crate::{
    document_probe::{digest, load_bytes},
    project_profiles::{Language, Profile},
    project_review::{required, Phase},
    project_snapshot::{ProjectSnapshot, Reason},
};
use serde::Serialize;
use std::{collections::BTreeMap, fs, io::Write, path::Path};

#[cfg(test)]
pub(crate) mod tests;

const CARGO: &str = "[package]\nname = \"escape_demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\nrust-version = \"1.70\"\n\n[workspace]\n";
const LOCK: &str = "version = 3\n\n[[package]]\nname = \"escape_demo\"\nversion = \"0.1.0\"\n";
const RUST_GUARD: &str = "        if self.held {\n            return false;\n        }\n";

fn rust_tests(phase: Phase) -> String {
    let mut text = String::from("use escape_demo::first_stop;\n");
    for s in required(phase) {
        text.push_str(&format!(
            "\n#[test]\nfn {}() {{\n    assert_eq!(first_stop({:?}), {});\n}}\n",
            s.id, s.events, s.expected
        ));
    }
    text
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Tree(pub BTreeMap<String, String>);

impl Tree {
    pub fn version(&self) -> String {
        let mut data = Vec::new();
        for (file, text) in &self.0 {
            data.extend_from_slice(file.as_bytes());
            data.push(0);
            data.extend_from_slice(digest(text.as_bytes()).as_bytes());
        }
        digest(&data)
    }

    pub(crate) fn suite(&self, source: &str, language: Language, public_contract: bool) -> String {
        if public_contract {
            let mut checks = self.with_audit(language);
            checks.0.remove(source);
            return checks.version();
        }
        let mut assertions = self.clone();
        assertions.0.remove(source);
        assertions.0.insert(
            "contract".into(),
            include_str!("../../../dev/fixtures/escape.json").into(),
        );
        assertions
            .0
            .insert("control".into(), rust_tests(Phase::Audit));
        assertions.version()
    }

    pub fn write(&self, folder: &Path) -> Result<(), Reason> {
        for (name, text) in &self.0 {
            let path = folder.join(name);
            fs::create_dir_all(path.parent().ok_or(Reason::CopyFailed)?)
                .map_err(|_| Reason::CopyFailed)?;
            let mut file = fs::File::options()
                .write(true)
                .create_new(true)
                .open(path)
                .map_err(|_| Reason::CopyFailed)?;
            file.write_all(text.as_bytes())
                .map_err(|_| Reason::CopyFailed)?;
        }
        Ok(())
    }

    pub fn unchanged(&self, folder: &Path) -> bool {
        self.0.iter().all(|(name, text)| {
            load_bytes(&folder.join(name), text.len() as u64)
                .is_ok_and(|bytes| bytes == text.as_bytes())
        })
    }

    pub fn with_audit(&self, language: Language) -> Self {
        let mut tree = self.clone();
        if language == Language::Rust {
            tree.0
                .insert("tests/control.rs".into(), rust_tests(Phase::Audit));
        }
        tree
    }
}

struct Source {
    path: &'static str,
    fixed: &'static str,
    guard: &'static str,
}

fn entry(language: Language) -> Source {
    use Language::*;
    let (path, fixed, guard) = match language {
        Rust => (
            "src/escape.rs",
            include_str!("project_examples/templates/escape.rs.in"),
            RUST_GUARD,
        ),
        Python => (
            "gesture.py",
            include_str!("project_examples/templates/gesture.py"),
            "        if held:\n            continue\n",
        ),
        Javascript | Web => (
            "gesture.mjs",
            include_str!("project_examples/templates/gesture.mjs"),
            "    if (held) continue;\n",
        ),
        Typescript => (
            "gesture.ts",
            include_str!("project_examples/templates/gesture.ts"),
            "    if (held) continue;\n",
        ),
        Csharp => (
            "Gesture.cs",
            include_str!("project_examples/templates/Gesture.cs"),
            "            if (held) continue;\n",
        ),
        C => (
            "gesture.c",
            include_str!("project_examples/templates/gesture.c"),
            "        if (held) continue;\n",
        ),
        Cpp => (
            "gesture.cpp",
            include_str!("project_examples/templates/gesture.cpp"),
            "        if (held) continue;\n",
        ),
        Java => (
            "Gesture.java",
            include_str!("project_examples/templates/Gesture.java"),
            "            if (held) continue;\n",
        ),
        Kotlin => (
            "Gesture.kt",
            include_str!("project_examples/templates/Gesture.kt"),
            "        if (held) continue\n",
        ),
        Go => (
            "gesture.go",
            include_str!("project_examples/templates/gesture.go"),
            "\t\tif held {\n\t\t\tcontinue\n\t\t}\n",
        ),
        Php => (
            "gesture.php",
            include_str!("project_examples/templates/gesture.php"),
            "        if ($held) continue;\n",
        ),
        Sql => (
            "gesture.sql",
            include_str!("project_examples/templates/gesture.sql"),
            "      AND prior_kind = 'U'\n",
        ),
        Powershell => (
            "gesture.ps1",
            include_str!("project_examples/templates/gesture.ps1"),
            "        if ($held) { continue }\n",
        ),
    };
    Source { path, fixed, guard }
}

pub(crate) fn exercise(language: Language) -> Tree {
    use Language::*;
    let mut files = BTreeMap::new();
    let source = entry(language);
    files.insert(
        source.path.to_owned(),
        source.fixed.replacen(source.guard, "", 1),
    );
    match language {
        Rust => {
            files.insert("Cargo.toml".into(), CARGO.into());
            files.insert("Cargo.lock".into(), LOCK.into());
            files.insert(
                "src/lib.rs".into(),
                "mod escape;\npub use escape::{first_stop, Gesture};\n".into(),
            );
            files.insert("tests/gestures.rs".into(), rust_tests(Phase::Full));
        }
        Javascript | Web => {
            files.insert(
                "check.mjs".into(),
                include_str!("project_examples/templates/check.mjs").into(),
            );
            if language == Web {
                files.insert(
                    "index.html".into(),
                    include_str!("project_examples/templates/index.html").into(),
                );
            }
        }
        _ => {}
    }
    Tree(files)
}

#[derive(Debug, Clone, Serialize)]
pub struct Diff {
    pub file: usize,
    pub path: String,
    pub before: String,
    pub after: String,
    pub start: usize,
    pub context: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<String>,
    pub added: Vec<String>,
    pub following: Vec<String>,
}

#[derive(Clone)]
pub(crate) struct Lesson {
    pub language: Language,
    pub before: Tree,
    pub after: Tree,
    pub source: &'static str,
    pub diff: Option<Diff>,
    pub suite: String,
    pub contract: Option<crate::project_contracts::ContractChange>,
}

// The portable prototype ships a *fixed* Rust project. Check each digest
// separately and also accept its documented unpatched variant. No patch is
// proposed when the captured module already ignores auto-repeat.
fn prototype(name: &str, text: &str) -> bool {
    let expected = match name {
        "Cargo.toml" => "e4485639a9cb0c56b92c836b0729b3aee50319828e2082c5526fb900d8470145",
        "Cargo.lock" => "9156b783f17ff09b145198f8dd8e1118d05041ce7bbcf1f722296d985eab3bd8",
        "src/lib.rs" => "678690b430b92be17b48afa002a7eefa7957cf2b1719eb9c6281dbdbb95cade0",
        "src/escape.rs" => "d38113fc450085ce5cc266c27fffb0e23afa9d309d2257dc1a51c148b13492e9",
        "tests/gestures.rs" => "af6f37b7dda2830e75223acf8f4052b9a43e9d8e36d064644f9dcf55b70b5ed0",
        _ => return false,
    };
    digest(text.as_bytes()) == expected
}

// The two reviewed Rust modules have no multiline strings or block
// comments. Removing only bounded, isolated line comments for comparison
// leaves all executable tokens, attributes and test assertions unchanged.
// The actual candidate is always built from the full, unstripped input.
pub(crate) fn rust_body(text: &str) -> Option<String> {
    let mut body = String::new();
    let mut notes = 0;
    for line in text.split_inclusive('\n') {
        if line.trim_start_matches([' ', '\t']).starts_with("// ") {
            notes += line.len();
            if notes > 4096
                || line
                    .chars()
                    .any(|c| matches!(c,'\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
            {
                return None;
            }
        } else {
            body.push_str(line);
        }
    }
    Some(body)
}

fn approved_module(language: Language, text: &str, source: &Source) -> Option<String> {
    if text == source.fixed {
        return Some(text.to_owned());
    }
    if language != Language::Rust {
        return (text == source.fixed.replacen(source.guard, "", 1))
            .then(|| source.fixed.to_owned());
    }
    let content = rust_body(text)?;
    let own = rust_body(source.fixed)?;
    if content == own || prototype(source.path, &content) {
        return Some(text.to_owned());
    }
    if content != own.replacen(source.guard, "", 1)
        && digest(content.as_bytes())
            != "41dc7909364f0e5c53c458b0ce3d05f133e6e714be033e20f193382858c7cce0"
    {
        return None;
    }
    let position = text.find("\n        self.held = true;\n")? + 1;
    let mut proposed = text.to_owned();
    proposed.insert_str(position, source.guard);
    Some(proposed)
}

pub(crate) fn normalized(text: &str) -> Option<String> {
    let clean = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    (!clean.contains('\r')).then_some(clean)
}

pub(crate) fn recognize(
    snap: &ProjectSnapshot,
    profile: &Profile,
) -> Result<Option<Lesson>, Reason> {
    if let Some(lesson) = crate::project_contracts::recognize_contract(snap, profile)? {
        return Ok(Some(lesson));
    }
    let language = profile.language;
    let source = entry(language);
    let pattern = exercise(language);
    let prefix = if profile.directory.is_empty() {
        String::new()
    } else {
        format!("{}/", profile.directory)
    };
    let mut before = Tree::default();
    let mut after = Tree::default();
    let mut diff = None;
    let mut own = true;
    let mut archived = language == Language::Rust;
    for f in snap
        .overview()
        .files
        .iter()
        .filter(|f| f.root == profile.root)
    {
        let Some(path) = f.path.strip_prefix(&prefix) else {
            continue;
        };
        let Some(expected) = pattern.0.get(path) else {
            if path.ends_with(".md") || path == "LICENSE" {
                continue;
            }
            return Ok(None);
        };
        if f.active.bytes > 48 * 1024 {
            return Ok(None);
        }
        let Ok(text) = String::from_utf8(snap.read_file(f.id)?) else {
            return Ok(None);
        };
        let Some(clean) = normalized(&text) else {
            return Ok(None);
        };
        let mut next = text.clone();
        if path != source.path {
            own &= expected == &clean;
            archived &= prototype(path, &clean);
            if !own && !archived {
                return Ok(None);
            }
        } else {
            let Some(corrected) = approved_module(language, &clean, &source) else {
                return Ok(None);
            };
            if corrected != clean {
                let position = corrected.find(source.guard).ok_or(Reason::Changed)?;
                let original = if text.contains("\r\n") {
                    clean.replace('\n', "\r\n")
                } else {
                    clean.clone()
                };
                let Some(bom) = text.strip_suffix(&original) else {
                    return Ok(None);
                };
                if !matches!(bom, "" | "\u{feff}") {
                    return Ok(None);
                }
                next = if text.contains("\r\n") {
                    corrected.replace('\n', "\r\n")
                } else {
                    corrected.clone()
                };
                next.insert_str(0, bom);
                let lines: Vec<&str> = clean[..position].lines().collect();
                diff = Some(Diff {
                    file: f.id,
                    path: f.path.clone(),
                    before: f.active.sha256.clone(),
                    after: digest(next.as_bytes()),
                    start: lines.len() + 1,
                    context: lines[lines.len().saturating_sub(3)..]
                        .iter()
                        .map(|s| s.to_string())
                        .collect(),
                    removed: vec![],
                    added: source.guard.lines().map(str::to_owned).collect(),
                    following: clean[position..]
                        .lines()
                        .take(3)
                        .map(str::to_owned)
                        .collect(),
                });
            }
        }
        before.0.insert(path.to_owned(), text);
        after.0.insert(path.to_owned(), next);
    }
    if before.0.len() != pattern.0.len() {
        return Ok(None);
    }
    let suite = before.suite(source.path, language, false);
    Ok(Some(Lesson {
        language,
        before,
        after,
        source: source.path,
        diff,
        suite,
        contract: None,
    }))
}

impl Lesson {
    pub(crate) fn regression(&self) -> crate::project_review::Regression {
        if self.contract.is_some() {
            crate::project_review::Regression::Boundary
        } else {
            crate::project_review::Regression::Held
        }
    }
}
