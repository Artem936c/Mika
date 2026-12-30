//! Product-specific capabilities are observations of one running IDE. A file
//! extension or an installed product alone never enables search or debugging.
use super::{safe_label, Document, Product};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JetProduct {
    Idea,
    Pycharm,
    Webstorm,
    Rider,
    Clion,
    Goland,
    Phpstorm,
    Rustrover,
    Datagrip,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Module {
    Java,
    Kotlin,
    Python,
    Javascript,
    Rider,
    Cpp,
    Go,
    Php,
    Rust,
    Database,
    Debugger,
    Other,
}

impl Module {
    fn for_path(path: &Path) -> Self {
        let extension = path
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or_default();
        match extension.to_ascii_lowercase().as_str() {
            "java" => Self::Java,
            "kt" | "kts" => Self::Kotlin,
            "py" | "pyw" => Self::Python,
            "js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" => Self::Javascript,
            "cs" => Self::Rider,
            "cpp" | "cc" | "c" | "cxx" | "h" | "hpp" => Self::Cpp,
            "go" => Self::Go,
            "php" => Self::Php,
            "rs" => Self::Rust,
            "sql" => Self::Database,
            _ => Self::Other,
        }
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Configuration {
    pub kind: String,
    pub name: String,
}

impl Configuration {
    pub fn valid(&self) -> bool {
        safe_label(&self.kind) && safe_label(&self.name)
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JetBrains {
    pub product: JetProduct,
    pub build: String,
    pub module: Option<String>,
    pub language: Module,
    pub configuration: Option<Configuration>,
}

impl JetBrains {
    pub(super) fn valid(&self, path: &Path) -> bool {
        self.language == Module::for_path(path)
            && self.build.starts_with("243.")
            && self.build.len() <= 56
            && self
                .build
                .split('.')
                .all(|piece| !piece.is_empty() && piece.bytes().all(|b| b.is_ascii_digit()))
            && self.module.as_ref().is_none_or(|name| safe_label(name))
            && self
                .configuration
                .as_ref()
                .is_none_or(|config| self.module.is_some() && config.valid())
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Environment {
    pub indexing: bool,
    pub symbols: bool,
    pub modules: Vec<Module>,
}

impl Environment {
    pub(super) fn valid(&self) -> bool {
        self.modules.len() <= 11
            && self
                .modules
                .iter()
                .enumerate()
                .all(|(i, value)| value != &Module::Other && !self.modules[..i].contains(value))
    }
}

impl Document {
    pub fn can_show_symbols(&self) -> bool {
        self.identity.product == Product::JetBrains
            && self.identity.jetbrains.as_ref().is_some_and(|platform| {
                self.environment.as_ref().is_some_and(|env| {
                    !env.indexing && env.symbols && env.modules.contains(&platform.language)
                })
            })
    }

    pub fn can_show_pause(&self) -> bool {
        self.identity.product == Product::JetBrains
            && !self.dirty
            && self
                .environment
                .as_ref()
                .is_some_and(|env| !env.indexing && env.modules.contains(&Module::Debugger))
    }

    pub fn can_show_dialect(&self) -> bool {
        self.can_show_symbols()
            && self
                .identity
                .jetbrains
                .as_ref()
                .is_some_and(|jb| jb.language == Module::Database)
    }
}
