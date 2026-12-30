//! Language and package discovery from the filtered copy only. Even a script
//! called "test" in package.json is a hint, never a grant or a command line.
use crate::project_snapshot::{FileRecord, ProjectSnapshot, Reason};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[cfg(test)]
mod tests;

#[derive(Debug, Copy, Clone, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    Rust,
    Python,
    Javascript,
    Typescript,
    Csharp,
    C,
    Cpp,
    Java,
    Kotlin,
    Go,
    Php,
    Web,
    Sql,
    Powershell,
}

impl Language {
    pub const ALL: [Self; 14] = [
        Self::Rust,
        Self::Python,
        Self::Javascript,
        Self::Typescript,
        Self::Csharp,
        Self::C,
        Self::Cpp,
        Self::Java,
        Self::Kotlin,
        Self::Go,
        Self::Php,
        Self::Web,
        Self::Sql,
        Self::Powershell,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Rust => "Rust",
            Self::Python => "Python",
            Self::Javascript => "JavaScript",
            Self::Typescript => "TypeScript",
            Self::Csharp => "C#",
            Self::C => "C",
            Self::Cpp => "C++",
            Self::Java => "Java",
            Self::Kotlin => "Kotlin",
            Self::Go => "Go",
            Self::Php => "PHP",
            Self::Web => "Web",
            Self::Sql => "SQL",
            Self::Powershell => "PowerShell",
        }
    }

    pub fn tool(self) -> &'static str {
        match self {
            Self::Rust => "cargo",
            Self::Python => {
                if cfg!(windows) {
                    "python"
                } else {
                    "python3"
                }
            }
            Self::Javascript | Self::Typescript | Self::Web => "node",
            Self::Csharp => "dotnet",
            Self::C => "gcc",
            Self::Cpp => "g++",
            Self::Java | Self::Kotlin => "java",
            Self::Go => "go",
            Self::Php => "php",
            Self::Sql => "SQLite",
            Self::Powershell => "pwsh",
        }
    }

    pub(crate) fn extension(path: &str) -> Option<Self> {
        Some(
            match path.rsplit_once('.')?.1.to_ascii_lowercase().as_str() {
                "rs" => Self::Rust,
                "py" | "pyi" | "pyw" => Self::Python,
                "js" | "jsx" | "cjs" | "mjs" => Self::Javascript,
                "ts" | "tsx" | "cts" | "mts" => Self::Typescript,
                "cs" | "csx" => Self::Csharp,
                "c" => Self::C,
                "cpp" | "cxx" | "cc" | "ixx" | "hxx" | "hpp" => Self::Cpp,
                "java" => Self::Java,
                "kt" | "kts" => Self::Kotlin,
                "go" => Self::Go,
                "php" | "phtml" => Self::Php,
                "html" | "htm" | "svelte" | "vue" | "astro" | "css" => Self::Web,
                "sql" => Self::Sql,
                "ps1" | "psm1" | "psd1" => Self::Powershell,
                _ => return None,
            },
        )
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Hint {
    pub source: String,
    pub command: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Profile {
    pub root: usize,
    pub language: Language,
    pub directory: String,
    pub name: Option<String>,
    pub entry: Option<String>,
    pub manifest: Option<String>,
    pub workspace: Option<String>,
    pub lock: Option<String>,
    pub sdk: Option<String>,
    pub hints: Vec<Hint>,
}

impl Profile {
    pub fn tool(&self) -> &'static str {
        self.language.tool()
    }

    /// Versions here come from a trusted inventory or an approved tool probe,
    /// never from a filename in the project. Unsupported constraints stay unknown.
    pub fn preferred(&self, installed: &[&str]) -> Option<usize> {
        let Some(requirement) = self.sdk.as_deref() else {
            return (!installed.is_empty()).then_some(0);
        };
        let requirement = requirement.trim();
        let range = if requirement.starts_with(|c: char| c.is_ascii_digit()) {
            format!("={requirement}")
        } else {
            requirement.to_string()
        };
        let parsed = semver::VersionReq::parse(&range).ok();
        installed.iter().position(|v| {
            *v == requirement
                || parsed.as_ref().is_some_and(|r| {
                    semver::Version::parse(v).is_ok_and(|version| r.matches(&version))
                })
        })
    }
}

fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
}

fn name(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(_, file)| file)
}

fn ancestors(dir: &str) -> impl Iterator<Item = &str> {
    std::iter::successors(Some(dir), |p| (!p.is_empty()).then(|| parent(p)))
}

#[derive(Default)]
struct Directory<'a> {
    files: BTreeMap<String, &'a FileRecord>,
    packages: BTreeMap<Language, &'a FileRecord>,
    ci: Vec<Hint>,
    node: Option<serde_json::Value>,
    cargo: Option<toml::Value>,
    sdk: BTreeMap<Language, String>,
    names: BTreeMap<Language, String>,
}

fn safe(text: &str) -> Option<String> {
    let s = text.trim();
    if s.is_empty()
        || s.len() > 220
        || s.chars().any(|c| {
            c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        || crate::project_snapshot::sensitive(s)
    {
        None
    } else {
        Some(s.to_owned())
    }
}

impl<'a> Directory<'a> {
    fn read(&mut self, snap: &ProjectSnapshot, file: &'a FileRecord) -> Result<(), Reason> {
        use Language::*;
        let n = name(&file.path).to_ascii_lowercase();
        self.files.insert(n.clone(), file);
        let text = || -> Result<String, Reason> {
            if file.active.bytes > 256 * 1024 {
                return Ok(String::new());
            }
            snap.read_text(file.id)
        };
        let mut package = |lang| {
            self.packages.insert(lang, file);
        };
        match n.as_str() {
            "cargo.toml" => {
                self.cargo = text()?.parse::<toml::Table>().ok().map(toml::Value::Table);
                let manifest = self.cargo.as_ref();
                if let Some(dep) = manifest.and_then(|m| m.get("package")) {
                    if let Some(s) = dep.get("name").and_then(|v| v.as_str()).and_then(safe) {
                        self.names.insert(Rust, s);
                    }
                    if let Some(s) = dep
                        .get("rust-version")
                        .and_then(|v| v.as_str())
                        .and_then(safe)
                    {
                        self.sdk.insert(Rust, format!(">={s}"));
                    }
                    package(Rust);
                } else if manifest.is_none_or(|m| m.get("workspace").is_none()) {
                    package(Rust);
                }
            }
            "rust-toolchain.toml" | "rust-toolchain" => {
                let text = text()?;
                let pin = text
                    .parse::<toml::Table>()
                    .ok()
                    .as_ref()
                    .and_then(|v| v.get("toolchain")?.get("channel")?.as_str())
                    .and_then(safe)
                    .or_else(|| safe(&text));
                if let Some(pin) = pin {
                    self.sdk.insert(Rust, pin);
                }
            }
            "pyproject.toml" => {
                package(Python);
                if let Some(project) = text()?
                    .parse::<toml::Table>()
                    .ok()
                    .and_then(|mut t| t.remove("project"))
                {
                    if let Some(s) = project.get("name").and_then(|v| v.as_str()).and_then(safe) {
                        self.names.insert(Python, s);
                    }
                    if let Some(s) = project
                        .get("requires-python")
                        .and_then(|v| v.as_str())
                        .and_then(safe)
                    {
                        self.sdk.insert(Python, s);
                    }
                }
            }
            "requirements.txt" | "setup.cfg" => {
                self.packages.entry(Python).or_insert(file);
            }
            "package.json" => {
                package(Javascript);
                self.node = serde_json::from_str(&text()?).ok();
                if let Some(node) = &self.node {
                    if let Some(s) = node
                        .pointer("/name")
                        .and_then(|v| v.as_str())
                        .and_then(safe)
                    {
                        self.names.insert(Javascript, s);
                    }
                    if let Some(s) = node
                        .pointer("/engines/node")
                        .and_then(|v| v.as_str())
                        .and_then(safe)
                    {
                        self.sdk.insert(Javascript, s);
                    }
                }
            }
            "tsconfig.json" => package(Typescript),
            "global.json" => {
                if let Ok(j) = serde_json::from_str::<serde_json::Value>(&text()?) {
                    if let Some(s) = j
                        .pointer("/sdk/version")
                        .and_then(|v| v.as_str())
                        .and_then(safe)
                    {
                        self.sdk.insert(Csharp, s);
                    }
                }
            }
            n if n.ends_with(".csproj") => package(Csharp),
            n if n.ends_with(".sln") || n.ends_with(".slnx") => {
                self.packages.entry(Csharp).or_insert(file);
            }
            n if n.ends_with(".vcxproj") => package(Cpp),
            "pom.xml" | "build.gradle" => package(Java),
            "build.gradle.kts" => package(Kotlin),
            "go.mod" => {
                package(Go);
                for line in text()?.lines() {
                    if let Some(s) = line.strip_prefix("go ").and_then(safe) {
                        self.sdk.insert(Go, format!(">={s}"));
                    }
                    if let Some(s) = line.strip_prefix("module ").and_then(safe) {
                        self.names.insert(Go, s);
                    }
                }
            }
            "composer.json" => {
                package(Php);
                if let Ok(j) = serde_json::from_str::<serde_json::Value>(&text()?) {
                    if let Some(s) = j
                        .pointer("/require/php")
                        .and_then(|v| v.as_str())
                        .and_then(safe)
                    {
                        self.sdk.insert(Php, s);
                    }
                }
            }
            "ci.yml"
            | "ci.yaml"
            | "azure-pipelines.yml"
            | "azure-pipelines.yaml"
            | "jenkinsfile" => {
                for line in text()?.lines() {
                    let line = line.trim().trim_start_matches("- ").trim();
                    if let Some(command) = ["run:", "script:", "sh ", "bat "]
                        .into_iter()
                        .find_map(|prefix| line.strip_prefix(prefix))
                        .and_then(safe)
                    {
                        self.ci.push(Hint {
                            source: file.path.clone(),
                            command,
                        });
                    }
                    if self.ci.len() >= 6 {
                        break;
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
}

type Index<'a> = BTreeMap<&'a str, Directory<'a>>;

fn cargo_member(workspace: &toml::Value, relative: &str) -> bool {
    // A conservative subset. An unrecognized glob must not silently bind
    // a package to the lockfile of a different workspace.
    let member = |pattern: &str| {
        let pattern = pattern.trim_start_matches("./").trim_end_matches('/');
        pattern.split('/').count() == relative.split('/').count()
            && pattern
                .split('/')
                .zip(relative.split('/'))
                .all(|(a, b)| a == "*" || a == b)
    };
    let matches = |key| {
        workspace
            .get(key)
            .and_then(toml::Value::as_array)
            .is_some_and(|list| list.iter().filter_map(toml::Value::as_str).any(member))
    };
    matches("members") && !matches("exclude")
}

fn package_for<'a>(
    index: &Index<'a>,
    directory: &'a str,
    language: Language,
) -> (&'a str, Option<&'a FileRecord>) {
    use Language::*;
    for dir in ancestors(directory) {
        let Some(d) = index.get(dir) else { continue };
        if let Some(manifest) = d.packages.get(&language) {
            return (dir, Some(manifest));
        }
        let shared = match language {
            Web | Typescript => d.files.get("package.json"),
            C | Cpp => d.files.get("cmakelists.txt"),
            Kotlin | Java => d
                .files
                .get("build.gradle")
                .or_else(|| d.files.get("build.gradle.kts")),
            _ => None,
        };
        if let Some(file) = shared {
            return (dir, Some(file));
        }
    }
    ("", None)
}

fn entry_score(path: &str) -> (u8, usize, &str) {
    let priority = match name(path)
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "main" | "index" | "program" | "app" => 0,
        "lib" | "__main__" => 1,
        _ if path.contains("test") => 3,
        _ => 2,
    };
    (priority, path.len(), path)
}

fn profile(
    root: usize,
    index: &Index<'_>,
    language: Language,
    directory: &str,
    manifest: Option<&FileRecord>,
) -> Profile {
    use Language::*;
    let mut p = Profile {
        root,
        language,
        directory: directory.to_string(),
        manifest: manifest.map(|f| f.path.clone()),
        entry: None,
        name: None,
        workspace: None,
        lock: None,
        sdk: None,
        hints: vec![],
    };
    let context = if matches!(language, Typescript | Web) {
        Javascript
    } else {
        language
    };
    let locks: &[&str] = match language {
        Rust => &["cargo.lock"],
        Python => &["uv.lock", "poetry.lock", "pipfile.lock"],
        Javascript | Typescript | Web => &[
            "package-lock.json",
            "yarn.lock",
            "pnpm-lock.yaml",
            "npm-shrinkwrap.json",
        ],
        Csharp => &["packages.lock.json"],
        Go => &["go.sum"],
        Php => &["composer.lock"],
        Java | Kotlin => &["gradle.lockfile"],
        _ => &[],
    };
    for dir in ancestors(directory) {
        let Some(d) = index.get(dir) else { continue };
        let leaf = dir == directory;
        let mut belongs = leaf;
        if language == Rust {
            if let Some(workspace) = d.cargo.as_ref().and_then(|m| m.get("workspace")) {
                let child = directory
                    .strip_prefix(dir)
                    .unwrap_or(directory)
                    .trim_start_matches('/');
                belongs |= cargo_member(workspace, child);
                if belongs && p.workspace.is_none() {
                    p.workspace = d.files.get("cargo.toml").map(|f| f.path.clone());
                }
            }
        } else if context == Javascript && !leaf {
            if let Some(workspace) = d.node.as_ref().and_then(|n| n.get("workspaces")) {
                let child = directory
                    .strip_prefix(dir)
                    .unwrap_or(directory)
                    .trim_start_matches('/');
                belongs = workspace
                    .get("packages")
                    .unwrap_or(workspace)
                    .as_array()
                    .is_some_and(|items| {
                        items.iter().filter_map(|v| v.as_str()).any(|pat| {
                            pat == child
                                || pat
                                    .strip_suffix("/*")
                                    .is_some_and(|prefix| parent(child) == prefix)
                        })
                    });
                if belongs && p.workspace.is_none() {
                    p.workspace = d.files.get("package.json").map(|f| f.path.clone());
                }
            }
        }
        if belongs {
            if p.name.is_none() {
                p.name = d.names.get(&context).cloned();
            }
            if p.lock.is_none() {
                p.lock = locks
                    .iter()
                    .find_map(|key| d.files.get(*key).map(|f| f.path.clone()));
            }
            if context == Javascript {
                if let Some(scripts) = d.node.as_ref().and_then(|j| j.get("scripts")) {
                    for key in ["test", "check", "build", "start", "dev"] {
                        if let Some(command) =
                            scripts.get(key).and_then(|v| v.as_str()).and_then(safe)
                        {
                            p.hints.push(Hint {
                                source: format!("{} · {key}", d.files["package.json"].path),
                                command,
                            });
                        }
                    }
                }
            }
        }
        if let Some(sdk) = d.sdk.get(&context) {
            if p.sdk.is_none()
                || (language == Rust && p.sdk.as_ref().is_some_and(|s| s.starts_with(">=")))
            {
                p.sdk = Some(sdk.clone());
            }
        }
        p.hints.extend_from_slice(&d.ci);
        p.hints.truncate(8);
    }
    p
}

pub fn discover_profiles(snapshot: &ProjectSnapshot) -> Result<Vec<Profile>, Reason> {
    if !snapshot.active() {
        return Err(Reason::Revoked);
    }
    let mut profiles = vec![];
    for root in 0..snapshot.overview().roots.len() {
        let files = snapshot.overview().files.iter().filter(|f| f.root == root);
        let mut index = Index::new();
        for file in files.clone() {
            index
                .entry(parent(&file.path))
                .or_default()
                .read(snapshot, file)?;
        }
        let mut groups = BTreeMap::new();
        for (dir, data) in &index {
            for (lang, file) in &data.packages {
                groups.insert((*lang, *dir), profile(root, &index, *lang, dir, Some(file)));
            }
        }
        for file in files {
            if !snapshot.active() {
                return Err(Reason::Revoked);
            }
            let Some(lang) = Language::extension(&file.path) else {
                continue;
            };
            if file.path.ends_with(".gradle.kts") {
                continue;
            }
            let (dir, manifest) = package_for(&index, parent(&file.path), lang);
            let p = groups
                .entry((lang, dir))
                .or_insert_with(|| profile(root, &index, lang, dir, manifest));
            if p.entry
                .as_ref()
                .is_none_or(|entry| entry_score(&file.path) < entry_score(entry))
            {
                p.entry = Some(file.path.clone());
            }
        }
        profiles.extend(groups.into_values());
    }
    profiles.sort_by(|a, b| {
        let key = |p: &Profile| (p.lock.is_none(), p.language, p.root);
        key(a)
            .cmp(&key(b))
            .then_with(|| a.directory.cmp(&b.directory))
    });
    snapshot.active().then_some(profiles).ok_or(Reason::Revoked)
}
