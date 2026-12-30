//! Only the fixed parser can be compiled. The build never sees project text.
//! A single byte-for-byte product is bound to one review and its follow-ups.
//! Each pass receives a private installation that must still match on exit.
use super::execute::{checked_folder, write_new};
use super::*;
use crate::document_probe::load_bytes;
use std::{borrow::Cow, path::Path};

pub(super) struct Compiled {
    pub(super) sha256: String,
    bytes: Vec<u8>,
}

struct Part<'a> {
    name: &'a str,
    bytes: Cow<'a, [u8]>,
}

pub(super) struct Worker<'a>(Vec<Part<'a>>);

impl Worker<'_> {
    pub(super) fn install(&self, dir: &Path) -> Result<(), Verdict> {
        for part in &self.0 {
            let path = dir.join(part.name);
            write_new(&path, &part.bytes)?;
            #[cfg(unix)]
            if part.name == "Inspector" {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700))
                    .map_err(|_| Verdict::Runtime)?;
            }
        }
        Ok(())
    }

    pub(super) fn intact(&self, dir: &Path) -> bool {
        self.0
            .iter()
            .all(|part| write::matches(&dir.join(part.name), Some(&part.bytes)))
    }
}

impl Prepared {
    fn compile(
        &self,
        setup: &Setup,
        report: &Mutex<Report>,
        stop: &impl Fn() -> bool,
        product: &str,
    ) -> Result<(), Verdict> {
        let output = checked_folder(|dir| {
            let source = match self.plan.language {
                Language::Go => dir.join("Inspector.go"),
                Language::Csharp => dir.join("Inspector.cs"),
                _ => return Err(Verdict::Runtime),
            };
            write_new(&source, self.plan.driver.as_bytes())?;
            let command = invoke(
                &self.runtime,
                &setup.build,
                dir,
                Duration::from_secs(setup.timeout),
                stop,
            )?;
            let transcript = &command.transcript;
            let issue = blocked(transcript);
            let clean = transcript.exit == Some(0)
                && transcript.stderr.is_empty()
                && transcript.stdout.is_empty();
            report.lock().build = Some(command);
            if let Some(problem) = issue {
                return Err(problem);
            }
            if !clean {
                return Err(Verdict::Runtime);
            }
            if stop() {
                return Err(Verdict::Cancelled);
            }
            if !write::matches(&source, Some(self.plan.driver.as_bytes())) {
                return Err(Verdict::Changed);
            }
            let bytes =
                load_bytes(&dir.join(product), 16 * 1024 * 1024).map_err(|_| Verdict::Changed)?;
            if bytes.is_empty() {
                return Err(Verdict::Incomplete);
            }
            Ok(Compiled {
                sha256: digest(&bytes),
                bytes,
            })
        })?;
        if !self.runtime.unchanged() {
            return Err(Verdict::ToolChanged);
        }
        self.compiled.set(output).map_err(|_| Verdict::Changed)
    }

    fn typed_worker(&self, stop: &impl Fn() -> bool) -> Result<Worker<'_>, Verdict> {
        let read = |tool: &Tool, limit| {
            if stop() {
                return Err(Verdict::Cancelled);
            }
            let bytes = load_bytes(&tool.path, limit).map_err(|_| Verdict::ToolChanged)?;
            if digest(&bytes) != tool.sha256 {
                return Err(Verdict::ToolChanged);
            }
            Ok(bytes)
        };
        let compiler = self.runtime.tools.get(2).ok_or(Verdict::Runtime)?;
        let code = read(compiler, 16 * 1024 * 1024)?;
        let mut libraries = std::collections::BTreeMap::new();
        for tool in &self.runtime.tools[3..] {
            let name = tool
                .path
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or(Verdict::Runtime)?;
            let text =
                String::from_utf8(read(tool, 4 * 1024 * 1024)?).map_err(|_| Verdict::Runtime)?;
            if libraries.insert(name, text).is_some() {
                return Err(Verdict::ToolChanged);
            }
        }
        let declarations = serde_json::to_vec(&libraries).map_err(|_| Verdict::Runtime)?;
        Ok(Worker(vec![
            Part {
                name: "typed.cjs",
                bytes: Cow::Borrowed(self.plan.driver.as_bytes()),
            },
            Part {
                name: "compiler.cjs",
                bytes: Cow::Owned(code),
            },
            Part {
                name: "stdlib.json",
                bytes: Cow::Owned(declarations),
            },
        ]))
    }

    pub(super) fn worker(
        &self,
        report: &Mutex<Report>,
        stop: &impl Fn() -> bool,
    ) -> Result<Worker<'_>, Verdict> {
        if self.plan.types.is_some() {
            return self.typed_worker(stop);
        }
        let Some(setup) = &self.plan.setup else {
            let name = match self.plan.language {
                Language::Rust => return Ok(Worker(vec![])),
                Language::Java => "Inspector.java",
                Language::Python => "python.py",
                Language::Javascript | Language::Typescript => "node.cjs",
                _ => return Err(Verdict::Runtime),
            };
            return Ok(Worker(vec![Part {
                name,
                bytes: Cow::Borrowed(self.plan.driver.as_bytes()),
            }]));
        };
        let go = self.plan.language == Language::Go;
        let name = match self.plan.language {
            Language::Go => self
                .plan
                .command
                .executable
                .to_str()
                .ok_or(Verdict::Runtime)?,
            Language::Csharp => "Inspector.dll",
            _ => return Err(Verdict::Runtime),
        };
        if self.plan.action == Action::Scan {
            if self.compiled.get().is_some() || setup.reuse.is_some() {
                return Err(Verdict::Changed);
            }
            self.compile(setup, report, stop, name)?;
        }
        let product = self.compiled.get().ok_or(Verdict::Incomplete)?;
        if (self.plan.action != Action::Scan && setup.reuse.as_ref() != Some(&product.sha256))
            || product.sha256 != digest(&product.bytes)
        {
            return Err(Verdict::Changed);
        }
        report.lock().product_sha256 = Some(product.sha256.clone());
        let mut parts = vec![Part {
            name,
            bytes: Cow::Borrowed(&product.bytes),
        }];
        if !go {
            let config = self
                .runtime
                .dotnet_config
                .as_deref()
                .ok_or(Verdict::Runtime)?;
            parts.push(Part {
                name: "Inspector.runtimeconfig.json",
                bytes: Cow::Borrowed(config.as_bytes()),
            });
            for name in [
                "Microsoft.CodeAnalysis.dll",
                "Microsoft.CodeAnalysis.CSharp.dll",
            ] {
                if stop() {
                    return Err(Verdict::Cancelled);
                }
                let library = self
                    .runtime
                    .tools
                    .iter()
                    .find(|tool| tool.path.file_name().is_some_and(|part| part == name))
                    .ok_or(Verdict::Runtime)?;
                let bytes = load_bytes(&library.path, 32 * 1024 * 1024)
                    .map_err(|_| Verdict::ToolChanged)?;
                if digest(&bytes) != library.sha256 {
                    return Err(Verdict::ToolChanged);
                }
                parts.push(Part {
                    name,
                    bytes: Cow::Owned(bytes),
                });
            }
        }
        Ok(Worker(parts))
    }
}
