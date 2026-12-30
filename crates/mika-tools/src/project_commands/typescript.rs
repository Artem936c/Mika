//! Find a separate compiler installation. Do not evaluate an npm shim or the
//! TypeScript package in the chosen project. The SDK is part of the approval.
use super::*;
use crate::document_probe::load_bytes;

fn package(roots: &[String]) -> Option<PathBuf> {
    if let Some(home) = env::var_os("MIKA_TYPESCRIPT_SDK") {
        return resolve(Path::new(&home), roots);
    }
    let compiler = if cfg!(windows) { "tsc.cmd" } else { "tsc" };
    for dir in env::split_paths(&env::var_os("PATH")?).take(128) {
        let Some(path) = resolve(&dir.join(compiler), roots).filter(|p| p.is_file()) else {
            continue;
        };
        // Unix normally points at typescript/bin/tsc. npm on Windows
        // provides a .cmd launcher alongside its node_modules directory.
        let adjacent = dir.join("node_modules/typescript");
        let linked = path.parent().and_then(Path::parent);
        for candidate in [Some(adjacent.as_path()), linked].into_iter().flatten() {
            if let Some(root) = resolve(candidate, roots) {
                if root.join("lib/typescript.js").is_file() && root.join("package.json").is_file() {
                    return Some(root);
                }
            }
        }
    }
    None
}

pub(crate) fn supported(version: &str) -> bool {
    semver::Version::parse(version).is_ok_and(|v| {
        v.pre.is_empty() && v.build.is_empty() && v >= semver::Version::new(5, 6, 0) && v.major <= 6
    })
}

impl Runtime {
    pub(crate) fn type_checker(
        profile: &Profile,
        roots: &[String],
    ) -> Option<(Self, Program, String)> {
        if profile.language != Language::Typescript {
            return None;
        }
        let root = package(roots)?;
        let mut runtime = Self::resolve(profile, roots)?;
        let manifest = runtime.pin(&root.join("package.json"), roots)?;
        if manifest.parent() != Some(root.as_path()) {
            return None;
        }
        let package: serde_json::Value =
            serde_json::from_slice(&load_bytes(&manifest, 512 * 1024).ok()?).ok()?;
        let version = package["version"].as_str()?;
        if package["name"].as_str() != Some("typescript") || !supported(version) {
            return None;
        }
        let directory = root.join("lib");
        let compiler = runtime.pin(&directory.join("typescript.js"), roots)?;
        if compiler.parent() != Some(directory.as_path())
            || fs::metadata(&compiler).ok()?.len() > 16 * 1024 * 1024
        {
            return None;
        }
        let mut names = Vec::new();
        for (index, item) in fs::read_dir(&directory).ok()?.enumerate() {
            if index >= 512 {
                return None;
            }
            let name = item.ok()?.file_name().into_string().ok()?;
            if name.starts_with("lib.")
                && name.ends_with(".d.ts")
                && name
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.')
            {
                names.push(name);
            }
        }
        if names.len() > 160
            || !["lib.es2022.full.d.ts", "lib.es5.d.ts", "lib.dom.d.ts"]
                .iter()
                .all(|required| names.iter().any(|n| n == required))
        {
            return None;
        }
        names.sort();
        let mut size = 0;
        for name in names {
            let path = runtime.pin(&directory.join(&name), roots)?;
            let len = fs::metadata(&path).ok()?.len();
            size += len;
            if path != directory.join(name) || len > 4 * 1024 * 1024 || size > 16 * 1024 * 1024 {
                return None;
            }
        }
        let program = Program::new(
            &runtime.tools.first()?.path,
            &[
                "--permission",
                "--allow-fs-read=.",
                "--no-addons",
                "--disable-proto=throw",
                "--max-old-space-size=512",
                "--no-warnings",
                "typed.cjs",
            ],
        );
        Some((runtime, program, version.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_a_pinned_supported_release_can_supply_the_compiler() {
        assert!(super::supported("5.6.3"));
        assert!(super::supported("6.0.3"));
        for version in ["5.5.1", "7.0.0", "6.0.1-dev", "^6.0.3", "6.0.0+local"] {
            assert!(!super::supported(version));
        }
    }
}
