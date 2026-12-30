//! An editor can only narrow an existing, locally selected project grant.
//! The grant and the accepted version stay in memory and die with the task.
use crate::{project_scope::ProjectScope, work_order::Stamp};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

mod jetbrains;
pub use jetbrains::{Configuration, Environment, JetBrains, JetProduct, Module};

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Product {
    #[default]
    #[serde(rename = "vscode")]
    VsCode,
    #[serde(rename = "visual_studio")]
    VisualStudio,
    #[serde(rename = "jetbrains")]
    JetBrains,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Solution {
    pub solution: PathBuf,
    pub project: PathBuf,
    pub configuration: String,
    pub platform: String,
    pub project_configuration: String,
    pub project_platform: String,
    pub process: Option<u32>,
}

fn safe_label(label: &str) -> bool {
    !label.trim().is_empty()
        && label.len() <= 256
        && !label.chars().any(|c| {
            c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
}

impl Solution {
    fn valid(&self, scope: &ProjectScope, root: &Path) -> bool {
        self.solution.parent() == Some(root)
            && scope.permits(&self.solution)
            && self.project.starts_with(root)
            && scope.permits(&self.project)
            && safe_label(&self.configuration)
            && safe_label(&self.platform)
            && safe_label(&self.project_configuration)
            && safe_label(&self.project_platform)
            && self.process != Some(0)
    }
}

/// The adapter generates a new random window ID on activation. Neither the
/// operating system process ID nor a tab title on its own identifies a target.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Identity {
    pub product: Product,
    pub pid: u32,
    pub window: String,
    pub root: PathBuf,
    pub path: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub solution: Option<Solution>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jetbrains: Option<JetBrains>,
}

impl Identity {
    fn valid(&self, scope: &ProjectScope) -> bool {
        match self.product {
            Product::VsCode => self.solution.is_none() && self.jetbrains.is_none(),
            Product::JetBrains => {
                self.solution.is_none()
                    && self
                        .jetbrains
                        .as_ref()
                        .is_some_and(|jb| jb.valid(&self.path))
            }
            Product::VisualStudio => {
                self.jetbrains.is_none()
                    && self
                        .solution
                        .as_ref()
                        .is_some_and(|s| s.valid(scope, &self.root))
            }
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Features {
    pub reveal: bool,
    pub edit: bool,
    pub diagnostics: bool,
    pub tests: bool,
    pub debug: bool,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pause {
    pub id: String,
    pub line: u32,
}

impl Pause {
    fn valid(&self) -> bool {
        self.line != 0
            && self.id.len() == 36
            && self.id.bytes().enumerate().all(|(i, c)| {
                if matches!(i, 8 | 13 | 18 | 23) {
                    c == b'-'
                } else {
                    c.is_ascii_hexdigit()
                }
            })
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Document {
    pub identity: Identity,
    pub version: u64,
    /// Sorted, half-open UTF-16 code unit offsets, as in the editor APIs.
    pub selection: [u32; 2],
    pub dirty: bool,
    pub trusted: bool,
    pub features: Features,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<Environment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pause: Option<Pause>,
}

impl Document {
    fn valid(&self) -> bool {
        let environment = match (&self.identity.product, &self.environment) {
            (Product::JetBrains, Some(env)) => {
                env.valid()
                    && (!env.symbols || self.can_show_symbols())
                    && !self.features.diagnostics
            }
            (Product::JetBrains, None) | (_, Some(_)) => false,
            (_, None) => true,
        };
        self.trusted
            && environment
            && !self.features.tests
            && !self.features.debug
            && self.pause.as_ref().is_none_or(|pause| {
                self.identity.product == Product::VsCode
                    && !self.dirty
                    && !self.features.edit
                    && pause.valid()
            })
            && self.identity.pid > 0
            && (1..=96).contains(&self.identity.window.len())
            && self
                .identity
                .window
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            && self.selection[0] <= self.selection[1]
            && self.version < (1 << 53)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    Inspect,
    Refresh,
    Reveal,
    Edit,
}

pub struct IdeSession {
    scope: ProjectScope,
    current: Document,
}

impl IdeSession {
    pub fn start(scope: ProjectScope, root: &Path, path: &Path, current: Document) -> Option<Self> {
        (current.valid()
            && current.identity.valid(&scope)
            && scope.roots().iter().any(|r| r == root)
            && current.identity.root == root
            && current.identity.path == path
            && path.starts_with(root)
            && scope.permits(path))
        .then_some(Self { scope, current })
    }

    pub fn document(&self) -> &Document {
        &self.current
    }

    fn same_target(&self, owner: Stamp, observed: &Document) -> bool {
        self.scope.owner() == owner
            && observed.identity == self.current.identity
            && observed.valid()
            && self.scope.permits(&observed.identity.path)
    }

    /// Admission never promotes an inspection to a write. The caller must
    /// separately hold the one-shot choice of a concrete, reviewed change.
    pub fn permits(&self, owner: Stamp, observed: &Document, action: Operation) -> bool {
        if !self.same_target(owner, observed) {
            return false;
        }
        if action == Operation::Refresh {
            return observed.version >= self.current.version;
        }
        if *observed != self.current {
            return false;
        }
        match action {
            Operation::Inspect | Operation::Refresh => true,
            Operation::Reveal => observed.features.reveal,
            Operation::Edit => {
                observed.features.edit
                    && !observed.dirty
                    && observed.selection[0] < observed.selection[1]
            }
        }
    }

    /// Only adopt an edit after the caller has read the new text back and
    /// compared it to the exact proposed text.
    pub fn accept(&mut self, owner: Stamp, observed: &Document, action: Operation) -> bool {
        let valid = match action {
            Operation::Edit => {
                self.permits(owner, &self.current, action)
                    && self.same_target(owner, observed)
                    && observed.version > self.current.version
            }
            _ => self.permits(owner, observed, action),
        };
        if valid {
            self.current.clone_from(observed);
        }
        valid
    }
}
