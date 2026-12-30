//! Decide what can enter a local copy. Never ask a project script to
//! enumerate files or use Git's external filters to materialize them.
use super::{hash, Encoding, Lines, Reason, Version, MAX_FILE};
use ignore::gitignore::{Gitignore, GitignoreBuilder};
use regex::Regex;
use std::{path::Path, sync::OnceLock};

pub(crate) fn sensitive(s: &str) -> bool {
    static SENSITIVE: OnceLock<Regex> = OnceLock::new();
    let marker=SENSITIVE.get_or_init(||Regex::new(r#"(?ix)
        -----BEGIN\s(?:[A-Z0-9]+\s)*PRIVATE\sKEY-----
        |(?:gh[pousr]_|github_pat_|sk-(?:proj-)?|xox[baprs]-)[a-zA-Z0-9_\-]{14,}
        |(?:AKIA|ASIA)[A-Z0-9]{16}
        |(?:https?|ssh|ftp|postgres(?:ql)?|mysql|redis|mongodb)://[^\s/:]+:[^\s/@]+@
        |(?:access[_-]?token|api[_-]?key|auth[_-]?token|password|passwd|client[_-]?secret|private[_-]?key|secret|refresh[_-]?token|connectionstring)["']?\s*[:=]\s*["']?[^\s"']{4,}
        |Bearer\s+[A-Za-z0-9_.\-]{8,}
    "#).expect("fixed private value patterns"));
    use mika_core::journal::scrub::{contains_known_value, contains_secret_shape};
    if marker.is_match(s) || contains_known_value(s) {
        return true;
    }
    // Only the ambiguous assignment name is ignored in a code declaration
    // reading a property or calling a function. Check the value verbatim.
    // e.g. "const key = event.key;" and "let token = cancel.child_token();".
    static DECLARATION: OnceLock<Regex> = OnceLock::new();
    let declaration = DECLARATION.get_or_init(|| {
        Regex::new(r"\b(?:let|const|var)\s+(?:mut\s+)?(?:key|token)\s*=\s*([a-zA-Z_][a-zA-Z0-9_]*(?:\s*\(|\.[a-zA-Z_]))")
            .expect("fixed declaration pattern")
    });
    contains_secret_shape(&declaration.replace_all(s, " $1"))
}

pub(crate) fn name(name: &str, is_dir: bool) -> Result<(), Reason> {
    let n = name.to_lowercase();
    if n.starts_with('.')
        || n.starts_with('~')
        || n.ends_with('~')
        || [
            "id_rsa",
            "id_ecdsa",
            "id_ed25519",
            "authorized_keys",
            "known_hosts",
            "netrc",
            "npmrc",
            "pip.conf",
            "nuget.config",
            "gradle.properties",
            "local.properties",
            "kubeconfig",
            "settings.xml",
            "auth.json",
            "appsettings.production.json",
            "dockerconfigjson",
        ]
        .contains(&n.as_str())
        || [
            "credential",
            "secret",
            "private_key",
            "password",
            "service-account",
            "service_account",
            "keystore",
            "access-token",
            "access_token",
        ]
        .iter()
        .any(|p| n.contains(p))
        || sensitive(name)
    {
        return Err(Reason::Private);
    }
    if is_dir {
        return if crate::files::SKIP_DIRS.contains(&n.as_str())
            || [
                "out",
                "build",
                "dist",
                "bin",
                "obj",
                "debug",
                "release",
                "coverage",
                "__pycache__",
                "venv",
                "env",
                "vendor",
                "tmp",
                "temp",
                "generated",
                "cache",
                "logs",
                "packages-cache",
                "artifacts",
                "third_party",
                "bower_components",
                "deriveddata",
                "cmake-build-debug",
                "cmake-build-release",
                "test-results",
            ]
            .contains(&n.as_str())
        {
            Err(Reason::Generated)
        } else {
            Ok(())
        };
    }
    let ext = n.rsplit_once('.').map(|(_, e)| e).unwrap_or_default();
    if [
        "pem",
        "key",
        "pub",
        "p12",
        "pfx",
        "der",
        "kdbx",
        "jks",
        "cer",
        "crt",
        "env",
        "sqlite",
        "db",
        "ovpn",
        "rdp",
        "mobileprovision",
        "keystore",
        "snk",
        "p8",
        "pkcs12",
        "tfstate",
        "tfvars",
    ]
    .contains(&ext)
    {
        return Err(Reason::Private);
    }
    if [
        "log", "bak", "tmp", "pyc", "o", "obj", "exe", "dll", "bin", "jar", "lib", "zip", "pdb",
        "so", "dylib", "class", "map",
    ]
    .contains(&ext)
        || [
            ".min.js",
            ".min.css",
            ".generated.cs",
            ".g.cs",
            ".designer.cs",
            ".pb.go",
        ]
        .iter()
        .any(|e| n.ends_with(e))
    {
        return Err(Reason::Generated);
    }
    if [
        "makefile",
        "dockerfile",
        "license",
        "readme",
        "gemfile",
        "rakefile",
        "go.mod",
        "go.sum",
        "go.work",
        "yarn.lock",
        "cargo.lock",
        "rust-toolchain",
        "composer.lock",
        "poetry.lock",
        "uv.lock",
        "jenkinsfile",
        "cmakelists.txt",
        "gradlew",
        "mvnw",
    ]
    .contains(&n.as_str())
        || [
            "rs",
            "py",
            "pyi",
            "pyw",
            "js",
            "jsx",
            "ts",
            "tsx",
            "mjs",
            "cjs",
            "mts",
            "cts",
            "css",
            "less",
            "scss",
            "sass",
            "svelte",
            "vue",
            "astro",
            "html",
            "htm",
            "cs",
            "csx",
            "csproj",
            "fs",
            "fsproj",
            "sln",
            "slnx",
            "razor",
            "xaml",
            "props",
            "targets",
            "xml",
            "json",
            "jsonc",
            "json5",
            "md",
            "mdx",
            "txt",
            "rst",
            "toml",
            "ini",
            "cfg",
            "yaml",
            "yml",
            "gradle",
            "java",
            "kt",
            "kts",
            "groovy",
            "c",
            "cpp",
            "cxx",
            "cc",
            "h",
            "hpp",
            "hxx",
            "hh",
            "ixx",
            "cmake",
            "vcxproj",
            "go",
            "php",
            "phtml",
            "sql",
            "ps1",
            "psm1",
            "psd1",
            "bat",
            "cmd",
            "sh",
            "bash",
            "rb",
            "swift",
            "lua",
            "r",
            "scala",
            "dart",
            "zig",
            "proto",
            "graphql",
            "gql",
            "asm",
            "s",
            "csv",
            "tsv",
            "pl",
            "m",
            "mm",
            "ipynb",
            "vim",
            "tex",
            "ex",
            "exs",
            "clj",
            "hs",
            "jl",
            "nim",
            "vb",
            "vbs",
            "vbproj",
            "resx",
            "rc",
            "prisma",
            "tf",
            "dockerfile",
            "conf",
            "adoc",
            "feature",
            "nuspec",
            "dockerignore",
        ]
        .contains(&ext)
    {
        Ok(())
    } else {
        Err(Reason::Unsupported)
    }
}

pub(crate) fn ignore_at(dir: &Path, bytes: &[u8]) -> Result<Gitignore, Reason> {
    let text = std::str::from_utf8(bytes).map_err(|_| Reason::IgnoreRules)?;
    let mut builder = GitignoreBuilder::new(dir);
    builder
        .case_insensitive(cfg!(windows))
        .map_err(|_| Reason::IgnoreRules)?;
    for (i, line) in text.lines().enumerate() {
        if i >= 4096 || line.len() > 4096 {
            return Err(Reason::IgnoreRules);
        }
        builder
            .add_line(None, line)
            .map_err(|_| Reason::IgnoreRules)?;
    }
    builder.build().map_err(|_| Reason::IgnoreRules)
}

pub(crate) fn ignored(rules: &[Gitignore], path: &Path, dir: bool) -> bool {
    for matcher in rules.iter().rev() {
        let result = matcher.matched(path, dir);
        if result.is_whitelist() {
            return false;
        }
        if result.is_ignore() {
            return true;
        }
    }
    false
}

pub(crate) fn decode(bytes: &[u8]) -> Result<(Encoding, String), Reason> {
    if bytes.len() > MAX_FILE {
        return Err(Reason::TooLarge);
    }
    if bytes.starts_with(&[255, 254]) || bytes.starts_with(&[254, 255]) {
        if !bytes.len().is_multiple_of(2) {
            return Err(Reason::Binary);
        }
        let le = bytes[0] == 255;
        let units = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|u| {
                if le {
                    u16::from_le_bytes([u[0], u[1]])
                } else {
                    u16::from_be_bytes([u[0], u[1]])
                }
            })
            .collect::<Vec<_>>();
        return Ok((
            if le {
                Encoding::Utf16Le
            } else {
                Encoding::Utf16Be
            },
            String::from_utf16(&units).map_err(|_| Reason::Binary)?,
        ));
    }
    let (encoding, data) = match bytes.strip_prefix(b"\xef\xbb\xbf") {
        Some(rest) => (Encoding::Utf8Bom, rest),
        None => (Encoding::Utf8, bytes),
    };
    Ok((
        encoding,
        std::str::from_utf8(data)
            .map_err(|_| Reason::Binary)?
            .to_string(),
    ))
}

pub(crate) fn inspect(bytes: &[u8]) -> Result<Version, Reason> {
    let (encoding, text) = decode(bytes)?;
    if text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\t' | '\r' | '\n' | '\u{000c}'))
    {
        return Err(Reason::Binary);
    }
    if sensitive(&text) {
        return Err(Reason::Private);
    }
    let lf = text.matches('\n').count();
    let cr = text.matches('\r').count();
    let pairs = text.matches("\r\n").count();
    let lines = match (lf, cr, pairs) {
        (0, 0, _) => Lines::None,
        (_, 0, _) => Lines::Lf,
        (0, _, _) => Lines::Cr,
        (a, b, c) if a == b && b == c => Lines::Crlf,
        _ => Lines::Mixed,
    };
    Ok(Version {
        encoding,
        lines,
        sha256: hash(bytes),
        bytes: bytes.len(),
    })
}
