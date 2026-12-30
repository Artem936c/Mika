use super::*;
use crate::project_snapshot::FileRecord;

#[derive(Clone)]
pub(super) struct Source {
    pub meta: File,
    pub raw: Arc<Vec<u8>>,
    pub text: Arc<String>,
}

impl Source {
    pub(super) fn new(file: File, raw: Vec<u8>) -> Result<Self, Reason> {
        let version = filters::inspect(&raw)?;
        if version.sha256 != file.sha256 {
            return Err(Reason::Changed);
        }
        let (_, text) = filters::decode(&raw)?;
        Ok(Self {
            meta: file,
            raw: Arc::new(raw),
            text: Arc::new(text),
        })
    }

    #[cfg(test)]
    pub(super) fn test(id: usize, path: &str, text: &str) -> Self {
        let format = if path.ends_with(".py") {
            "python"
        } else {
            "ts_auto"
        };
        let file = File {
            id,
            path: path.into(),
            sha256: digest(text.as_bytes()),
            editor: None,
            format: format.into(),
        };
        Self::new(file, text.as_bytes().to_vec()).unwrap()
    }

    pub(super) fn changed(&self, bytes: Vec<u8>) -> Result<Self, Reason> {
        let mut meta = self.meta.clone();
        meta.sha256 = digest(&bytes);
        Self::new(meta, bytes)
    }

    pub(super) fn amend(&self, fix: &Correction) -> Result<Self, Reason> {
        if fix.id != self.meta.id || fix.previous != self.meta.sha256 || fix.line == 0 {
            return Err(Reason::Changed);
        }
        let normalized = self.text.replace("\r\n", "\n").replace('\r', "\n");
        let mut lines: Vec<_> = normalized.split('\n').collect();
        let line = lines
            .get_mut(fix.line - 1)
            .filter(|text| **text == fix.before)
            .ok_or(Reason::Conflict)?;
        *line = &fix.after;
        let selected = lines.join("\n");
        let result = plan_apply(&self.raw, &self.raw, selected.as_bytes())?;
        self.changed(result.bytes)
    }
}

fn source_path(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    if path.split('/').any(|part| {
        matches!(
            part,
            "test"
                | "tests"
                | "spec"
                | "specs"
                | "__tests__"
                | "fixtures"
                | "__fixtures__"
                | "__snapshots__"
        )
    }) {
        return false;
    }
    let name = path.rsplit('/').next().unwrap_or(&path);
    if (name.ends_with(".java") || name.ends_with(".cs"))
        && (name.starts_with("test")
            || [
                "test.java",
                "tests.java",
                "test.cs",
                "tests.cs",
                ".g.cs",
                ".designer.cs",
            ]
            .iter()
            .any(|s| name.ends_with(s)))
    {
        return false;
    }
    let first = name.split('.').next().unwrap_or(name);
    !matches!(
        first,
        "test"
            | "tests"
            | "spec"
            | "setup"
            | "conftest"
            | "jest"
            | "vite"
            | "vitest"
            | "webpack"
            | "rollup"
            | "playwright"
            | "eslint"
    ) && !name.starts_with("test_")
        && !name.starts_with("test-")
        && ![
            "_test.", "_tests.", ".test.", ".tests.", ".spec.", ".config.", ".d.ts",
        ]
        .iter()
        .any(|s| name.contains(s))
}

fn added_colon(line: &str, diagnostic: &str) -> Option<String> {
    if diagnostic != "expected ':'" {
        return None;
    }
    let code = line.trim_end();
    let head = code.trim_start();
    let head = head.strip_prefix("async ").unwrap_or(head);
    if !(matches!(head, "else" | "try" | "finally" | "except")
        || [
            "if ", "elif ", "for ", "while ", "def ", "class ", "with ", "except ", "match ",
            "case ",
        ]
        .iter()
        .any(|prefix| head.starts_with(prefix)))
        || code.ends_with(':')
        || code.contains('#')
    {
        return None;
    }
    Some(format!("{code}:{}", &line[code.len()..]))
}

fn close_call(line: &str, error: &Diagnostic, go: bool) -> Option<String> {
    let diagnostic = error.message.as_str();
    if go {
        if error.code != "GoSyntax"
            || error.column != Some(line.chars().count() + 1)
            || diagnostic != "missing ',' before newline in argument list"
            || line.trim_end().ends_with([',', '(', ';', '{'])
        {
            return None;
        }
    } else if !matches!(
        diagnostic,
        "missing ) after argument list"
            | "Expected ',', got ';'"
            | "Expected ')', got ';'"
            | "'(' was never closed"
    ) {
        return None;
    }
    let trimmed = line.trim_end();
    let code = if go || diagnostic == "'(' was never closed" {
        trimmed
    } else {
        trimmed.strip_suffix(';')?
    };
    if code.contains(['\'', '"', '`', '#', '/', '\\'])
        || ["assert ", "test(", "it(", "expect(", "assert."]
            .iter()
            .any(|s| code.trim_start().starts_with(s))
    {
        return None;
    }
    let mut depth = 0;
    let mut position = None;
    for (i, c) in code.char_indices() {
        match c {
            '(' => {
                if depth == 0 {
                    position = Some(i);
                }
                depth += 1;
            }
            ')' => {
                if depth == 0 {
                    return None;
                }
                depth -= 1;
            }
            _ => {}
        }
    }
    if depth != 1 || !code[..position?].ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    Some(format!("{code}){}", &line[code.len()..]))
}

fn terminator(line: &str, error: &Diagnostic, format: &str) -> Option<String> {
    let code = line.trim_end();
    let head = code.trim_start();
    let expected = matches!(
        (format, error.code.as_str(), error.message.as_str()),
        ("java", "compiler_err_expected", "';' expected") | ("csharp", "CS1002", "; expected")
    );
    if !expected
        || error.column != Some(code.encode_utf16().count() + 1)
        || !(head.starts_with("return ") || head.contains(" = "))
        || head.contains([';', '/', '{', '}', '"', '\'', '\\', '\t'])
        || head.ends_with(['=', '.', ',', '+', '-', '*', '?', ':'])
    {
        return None;
    }
    Some(format!("{code};{}", &line[code.len()..]))
}

fn rust_terminator(
    file: &Source,
    original: &str,
    next: &str,
    error: &Diagnostic,
) -> Option<String> {
    if error.code != "RustSyntax"
        || error.message != "expected `;`"
        || error.column != Some(next.chars().take_while(|c| c.is_whitespace()).count() + 1)
        || file
            .meta
            .path
            .rsplit('/')
            .next()?
            .eq_ignore_ascii_case("build.rs")
        || ["#[test]", "cfg(test)", "::test]", "mod tests"]
            .iter()
            .any(|s| file.text.contains(s))
    {
        return None;
    }
    let line = original.trim_end();
    let (binding, value) = line.trim_start().strip_prefix("let ")?.split_once(" = ")?;
    if !binding.starts_with(|c: char| c.is_ascii_alphabetic())
        || !binding
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_')
        || !value.ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
        || !value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | ' ' | '+' | '-' | '*' | '%'))
    {
        return None;
    }
    Some(format!("{line};{}", &original[line.len()..]))
}

pub(super) fn correction(file: &Source, error: &Diagnostic) -> Option<Correction> {
    if file.raw.len() > MAX_SOURCE || !source_path(&file.meta.path) {
        return None;
    }
    let version = filters::inspect(&file.raw).ok()?;
    if version.lines == Lines::Mixed
        || !matches!(version.encoding, Encoding::Utf8 | Encoding::Utf8Bom)
    {
        return None;
    }
    let rust = file.meta.format == "rust";
    // syn points to the next token when a statement lacks its terminator.
    // Keep this true compiler position in the report. The approved change
    // identifies the preceding declaration separately.
    let line = if rust {
        error.line?.checked_sub(1)?
    } else {
        error.line?
    };
    let text = file.text.replace("\r\n", "\n").replace('\r', "\n");
    let original = text.split('\n').nth(line.checked_sub(1)?)?;
    if original.len() > 512
        || original
            .chars()
            .any(|c| matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'|'\u{200b}'))
    {
        return None;
    }
    let after = if rust {
        rust_terminator(file, original, text.split('\n').nth(line)?, error)?
    } else if file.meta.format == "typed" {
        if file.meta.path.to_ascii_lowercase().contains(".d.") {
            return None;
        }
        types::property(original, error)?
    } else if matches!(file.meta.format.as_str(), "java" | "csharp") {
        terminator(original, error, &file.meta.format)?
    } else if file.meta.format == "python" && error.message == "expected ':'" {
        added_colon(original, &error.message)?
    } else {
        close_call(original, error, file.meta.format == "go")?
    };
    let mut result = Correction {
        id: file.meta.id,
        line,
        before: original.into(),
        after,
        previous: file.meta.sha256.clone(),
        next: String::new(),
        merged: false,
    };
    result.next = file.amend(&result).ok()?.meta.sha256;
    Some(result)
}

fn family(language: Language, candidate: Language) -> bool {
    language == candidate
        || matches!(
            (language, candidate),
            (Language::Typescript, Language::Javascript)
                | (Language::Javascript, Language::Typescript)
        )
}

fn below(path: &str, directory: &str) -> bool {
    directory.is_empty()
        || path
            .strip_prefix(directory)
            .is_some_and(|rest| rest.starts_with('/'))
}

fn record(file: &FileRecord, fmt: &str) -> File {
    File {
        id: file.id,
        path: file.path.clone(),
        sha256: file.active.sha256.clone(),
        editor: file.editor,
        format: fmt.into(),
    }
}

fn config(path: &str, profile: &Profile) -> bool {
    if [
        profile.manifest.as_ref(),
        profile.workspace.as_ref(),
        profile.lock.as_ref(),
    ]
    .into_iter()
    .flatten()
    .any(|p| p == path)
    {
        return true;
    }
    let file = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    match profile.language {
        Language::Rust => matches!(
            file.as_str(),
            "cargo.toml"
                | "cargo.lock"
                | "rust-toolchain"
                | "rust-toolchain.toml"
                | "rustfmt.toml"
                | "clippy.toml"
        ),
        Language::Go => matches!(
            file.as_str(),
            "go.mod" | "go.sum" | "go.work" | "go.work.sum"
        ),
        Language::Csharp => {
            matches!(
                file.as_str(),
                "global.json"
                    | "packages.lock.json"
                    | "directory.build.props"
                    | "directory.build.targets"
                    | "directory.packages.props"
            ) || [".csproj", ".sln", ".slnx"]
                .iter()
                .any(|ext| file.ends_with(ext))
        }
        Language::Java => matches!(
            file.as_str(),
            "pom.xml"
                | "build.gradle"
                | "build.gradle.kts"
                | "settings.gradle"
                | "settings.gradle.kts"
                | "gradle.lockfile"
        ),
        Language::Python => matches!(
            file.as_str(),
            "pyproject.toml"
                | "requirements.txt"
                | "setup.cfg"
                | "pytest.ini"
                | "tox.ini"
                | "mypy.ini"
                | "pyrightconfig.json"
        ),
        _ => {
            matches!(
                file.as_str(),
                "package.json"
                    | "vite.config.ts"
                    | "vite.config.js"
                    | "vitest.config.ts"
                    | "vitest.config.js"
                    | "eslint.config.js"
                    | "webpack.config.js"
            ) || ((file.starts_with("tsconfig.") || file.starts_with("jsconfig."))
                && file.ends_with(".json"))
        }
    }
}

pub(super) fn version(plan: &Plan, files: &[Source]) -> Result<String, Reason> {
    let material: Vec<_> = files.iter().map(|src| &src.meta).collect();
    let data = serde_json::to_vec(&(
        plan.root,
        plan.profile,
        plan.language,
        &plan.configs,
        material,
        &plan.worker_sha256,
        &plan.tools,
        &plan.probes,
        plan.types.as_ref().map(|t| &t.compiler),
        plan.setup
            .as_ref()
            .map(|setup| (&setup.build, setup.timeout)),
        &plan.command,
    ))
    .map_err(|_| Reason::Unreadable)?;
    Ok(digest(&data))
}

impl Prepared {
    pub(super) fn scan(
        snapshot: &ProjectSnapshot,
        profiles: &[Profile],
        index: usize,
        typed: bool,
    ) -> Result<Self, Reason> {
        let profile = profiles.get(index).cloned().ok_or(Reason::Outside)?;
        if typed && profile.language != Language::Typescript {
            return Err(Reason::Unsupported);
        }
        let node = !typed
            && matches!(
                profile.language,
                Language::Javascript | Language::Typescript
            );
        let driver = match profile.language {
            Language::Typescript if typed => include_str!("typed.cjs"),
            Language::Rust => include_str!("embedded.rs"),
            Language::Go => include_str!("Inspector.go"),
            Language::Csharp => include_str!("Inspector.cs"),
            Language::Java => include_str!("Inspector.java"),
            Language::Python => include_str!("python.py"),
            Language::Javascript | Language::Typescript => include_str!("node.cjs"),
            _ => return Err(Reason::Unsupported),
        };
        let view = snapshot.overview();
        let scope = snapshot.source_scope();
        let member = |f: &&FileRecord| {
            f.root == profile.root
                && below(&f.path, &profile.directory)
                && !profiles.iter().any(|other| {
                    other.root == profile.root
                        && family(profile.language, other.language)
                        && other.directory.len() > profile.directory.len()
                        && below(&f.path, &other.directory)
                })
        };
        let mut configs = Vec::new();
        let mut module = "auto";
        for file in &view.files {
            if file.root != profile.root {
                continue;
            }
            if (member(&file) && config(&file.path, &profile))
                || [profile.workspace.as_ref(), profile.lock.as_ref()]
                    .into_iter()
                    .flatten()
                    .any(|p| p == &file.path)
            {
                if configs.len() >= 128 {
                    return Err(Reason::Limit);
                }
                configs.push(record(file, "config"));
                if node
                    && file.path.rsplit('/').next() == Some("package.json")
                    && file.active.bytes <= MAX_SOURCE
                {
                    let manifest: serde_json::Value =
                        serde_json::from_str(&snapshot.read_text(file.id)?).unwrap_or_default();
                    module = match manifest["type"].as_str() {
                        Some("module") => "module",
                        Some("commonjs") => "common",
                        _ => "auto",
                    };
                }
            }
        }
        let mut before = vec![];
        let mut omitted = vec![];
        let mut size = 0;
        for file in view.files.iter().filter(member) {
            if !Language::extension(&file.path).is_some_and(|lang| family(profile.language, lang)) {
                continue;
            }
            let extension = file
                .path
                .rsplit('.')
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            let format = match extension.as_str() {
                "ts" | "tsx" | "mts" | "cts" if typed => "typed".into(),
                _ if typed => {
                    omitted.push(file.path.clone());
                    continue;
                }
                "rs" => "rust".into(),
                "cs" => "csharp".into(),
                "go" => "go".into(),
                "java" => "java".into(),
                "py" | "pyw" | "pyi" => "python".to_string(),
                "js" => format!("js_{module}"),
                "mjs" => "js_module".into(),
                "cjs" => "js_common".into(),
                "ts" if !file.path.ends_with(".d.ts") => format!("ts_{module}"),
                "mts" if !file.path.ends_with(".d.mts") => "ts_module".into(),
                "cts" if !file.path.ends_with(".d.cts") => "ts_common".into(),
                _ => {
                    omitted.push(file.path.clone());
                    continue;
                }
            };
            size += file.active.bytes;
            if size > MAX_PACKAGE || before.len() >= MAX_FILES {
                return Err(Reason::Limit);
            }
            before.push(Source::new(
                record(file, &format),
                snapshot.read_file(file.id)?,
            )?);
        }
        if before.is_empty() {
            return Err(Reason::Unsupported);
        }
        let (runtime, build, command, types) = if typed {
            let (runtime, command, compiler) =
                Runtime::type_checker(&profile, &view.roots).ok_or(Reason::MissingRuntime)?;
            (
                runtime,
                None,
                command,
                Some(TypeCheck {
                    compiler,
                    map_sha256: String::new(),
                    after_sha256: None,
                }),
            )
        } else {
            let (runtime, build, command) =
                Runtime::inspection(&profile, &view.roots).ok_or(Reason::MissingRuntime)?;
            (runtime, build, command, None)
        };
        let mut plan = Plan {
            task_id: view.task_id,
            epoch: view.epoch,
            ticket: new_ticket()?,
            action: Action::Scan,
            profile: index,
            root: profile.root,
            language: profile.language,
            version: String::new(),
            after: None,
            configs,
            files: before.iter().map(|f| f.meta.clone()).collect(),
            omitted,
            tools: runtime.tools.clone(),
            probes: runtime.probes.clone(),
            types,
            setup: build.map(|build| Setup {
                build,
                timeout: if profile.language == Language::Go {
                    360
                } else {
                    90
                },
                reuse: None,
            }),
            command,
            driver,
            worker_sha256: digest(driver.as_bytes()),
            phases: vec![Phase::Before, Phase::Audit],
            timeout: if typed { 120 } else { SECONDS },
            changes: vec![],
        };
        plan.version = version(&plan, &before)?;
        let identity = original(view, profile.root).ok_or(Reason::Changed)?;
        let mut prepared = Self {
            plan,
            profile,
            before,
            after: vec![],
            runtime,
            compiled: Arc::new(OnceLock::new()),
            scope,
            identity,
            expected: vec![],
            installed: None,
            created: Instant::now(),
        };
        prepared.refresh_types()?;
        Ok(prepared)
    }
}
