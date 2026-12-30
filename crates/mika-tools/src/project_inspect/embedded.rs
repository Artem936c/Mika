//! Fixed, non-interactive syntax worker. It has no workspace API, rustc,
//! Cargo, module loader, macro expander or emitter.
use crate::document_probe::{digest, load_bytes};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, io::Write};

pub(crate) const FLAG: &str = "--mika-parse-rust";
pub(crate) const VERSION: &str = "2.0.119";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Unit {
    id: usize,
    format: String,
    source: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    version: String,
    audit: bool,
    files: Vec<Unit>,
}

#[derive(Serialize)]
struct Error {
    code: &'static str,
    line: usize,
    column: usize,
    message: String,
}

#[derive(Serialize)]
struct Item {
    id: usize,
    sha256: String,
    ok: bool,
    error: Option<Error>,
}

fn diagnose(source: &str, audit: bool) -> Option<Error> {
    let parsed = syn::parse_file(source);
    let failure = match parsed {
        // Materialize tokens in a second parser entry point on the control
        // pass. parse_file alone handles executable-script shebangs.
        Ok(_) if audit && !source.starts_with("#!") => {
            let tokens = match source.parse::<proc_macro2::TokenStream>() {
                Ok(tokens) => tokens,
                Err(problem) => {
                    return Some(Error {
                        code: "RustToken",
                        line: problem.span().start().line,
                        column: problem.span().start().column + 1,
                        message: "Token stream was not reproduced".into(),
                    })
                }
            };
            syn::parse2::<syn::File>(tokens).err()?
        }
        Ok(_) => return None,
        Err(problem) => problem,
    };
    let at = failure.span().start();
    Some(Error {
        code: "RustSyntax",
        line: at.line,
        column: at.column + 1,
        message: failure.to_string().chars().take(300).collect(),
    })
}

fn examine(input: &[u8]) -> Option<(Vec<u8>, i32)> {
    let request: Request = serde_json::from_slice(input).ok()?;
    if request.version.len() != 64
        || !request.version.bytes().all(|b| b.is_ascii_hexdigit())
        || request.files.is_empty()
        || request.files.len() > 384
    {
        return None;
    }
    let mut ids = BTreeSet::new();
    let mut bytes = 0;
    for file in &request.files {
        bytes += file.source.len();
        if file.id >= 6000
            || !ids.insert(file.id)
            || file.format != "rust"
            || file.source.len() > 2 * 1024 * 1024
            || bytes > 8 * 1024 * 1024
        {
            return None;
        }
    }
    let audit = request.audit;
    let control = diagnose("fn clean(n: u32) -> u32 { n+1 }", audit).is_none()
        && diagnose("fn broken(){\n let x=2\n let y=3;\n}", audit)
            .is_some_and(|error| error.line == 3);
    let files: Vec<_> = request
        .files
        .into_iter()
        .map(|file| {
            let error = diagnose(&file.source, audit);
            Item {
                id: file.id,
                sha256: digest(file.source.as_bytes()),
                ok: error.is_none(),
                error,
            }
        })
        .collect();
    let status = i32::from(files.iter().any(|file| !file.ok));
    let response = serde_json::json!({"version":request.version,"audit":audit,"control":control,"files":files});
    Some((serde_json::to_vec(&response).ok()?, status))
}

pub fn worker_exit() -> Option<i32> {
    let mut args = std::env::args_os().skip(1);
    if args.next()? != FLAG {
        return None;
    }
    if let Some(option) = args.next() {
        return Some(
            if option == "--version"
                && args.next().is_none()
                && writeln!(std::io::stdout().lock(), "syn {VERSION}").is_ok()
            {
                0
            } else {
                2
            },
        );
    }
    Some(run().unwrap_or(2))
}

fn run() -> Option<i32> {
    let directory = std::env::current_dir().ok()?;
    if std::env::var_os("HOME").as_deref() != Some(directory.join(".mika-home").as_os_str()) {
        return None;
    }
    let bytes = load_bytes(&directory.join("sources.json"), 32 * 1024 * 1024).ok()?;
    let (output, result) = examine(&bytes)?;
    std::io::stdout().lock().write_all(&output).ok()?;
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_parser_reports_physical_positions_without_expanding_rust_code() {
        let source = "fn total(n:u32) -> u32 {\n    let amount = n * 2\n    amount\n}\n";
        for audit in [true, false] {
            let error = diagnose(source, audit).unwrap();
            assert_eq!(error.message, "expected `;`");
            assert_eq!((error.line, error.column), (3, 5));
            assert!(diagnose(
                "#[path=\"/not-available\"] mod example; include!(\"no-file\");",
                audit
            )
            .is_none());
            assert!(diagnose(
                "#!/usr/bin/env ignored\nfn main() { panic!(\"never run\"); }",
                audit
            )
            .is_none());
        }
    }

    #[test]
    fn malformed_or_oversized_worker_requests_never_produce_evidence() {
        let file = serde_json::json!({"id":12,"format":"rust","source":"fn ok() {}"});
        let packet = |files: serde_json::Value| {
            serde_json::to_vec(&serde_json::json!({
                "files":files,"version":"1".repeat(64),"audit":false
            }))
            .unwrap()
        };
        let valid = packet(serde_json::json!([file]));
        let (bytes, status) = examine(&valid).unwrap();
        assert_eq!(status, 0);
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&bytes).unwrap()["files"][0]["id"],
            12
        );
        for files in [
            serde_json::json!([]),
            serde_json::json!([file, file]),
            serde_json::json!([{"id":1,"format":"csharp","source":"fn ok() {}"}]),
            serde_json::json!([{"id":1,"format":"rust","source":"fn ok() {}","path":"no"}]),
            serde_json::json!([{"id":1,"format":"rust","source":"x".repeat(2*1024*1024+1)}]),
            serde_json::json!(vec![file; 385]),
        ] {
            assert!(examine(&packet(files)).is_none());
        }
        assert!(examine(b"{}").is_none());
    }
}
