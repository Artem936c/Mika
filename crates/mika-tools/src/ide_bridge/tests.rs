use super::*;
use mika_core::{work_order::WorkOrders, EventBus};
use serde_json::{json, Value};
use std::{fs, path::Path};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

async fn open(path: &Path) -> (WorkOrders, ProjectReviews) {
    let root = path.to_owned();
    let reviews = ProjectReviews::default();
    let orders = WorkOrders::new(EventBus::new(32));
    let view = reviews
        .open(orders.clone(), 45, move || Ok(Some((vec![root], vec![]))))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(view.files.len(), 1);
    (orders, reviews)
}

#[tokio::test]
async fn ide_copy_adopts_only_a_current_buffer_and_preserves_bom() {
    let temp = tempfile::tempdir().unwrap();
    let original = temp.path().join("sample.ts");
    fs::write(&original, "\u{feff}hello\r\n").unwrap();
    let (orders, reviews) = open(temp.path()).await;
    let target = reviews.ide_target(45, 0).unwrap();
    assert!(reviews.ide_target(45, 1).is_err());
    assert!(reviews.ide_target(42, 0).is_err());
    assert!(!reviews.verified_change(45, 0, "old", "new"));
    assert!(reviews.verified_text(45, 0, "old").is_none());
    assert!(reviews.adopt_ide(&target, 5, "password=abc123").is_err());
    assert_eq!(reviews.read(45, 0).unwrap().text, "hello\r\n");
    let view = reviews.adopt_ide(&target, 7, "Привет 🐱\n").unwrap();
    assert_eq!(view.files[0].editor, Some(7));
    assert_eq!(
        view.files[0].active.encoding,
        crate::project_snapshot::Encoding::Utf8Bom
    );
    assert_eq!(reviews.read(45, 0).unwrap().text, "Привет 🐱\r\n");
    assert!(reviews.adopt_ide(&target, 6, "stale").is_err());
    assert_eq!(fs::read_to_string(&original).unwrap(), "\u{feff}hello\r\n");
    let fresh = reviews.ide_target(45, 0).unwrap();
    fs::write(&original, "user edit").unwrap();
    assert!(reviews.adopt_ide(&fresh, 9, "incoming").is_err());
    orders.stop_control();
    assert!(reviews.adopt_ide(&fresh, 10, "late").is_err());
    reviews.shutdown().await.unwrap();
    assert_eq!(fs::read_to_string(&original).unwrap(), "user edit");
}

#[test]
fn ide_utf16_selection_must_span_the_entire_verified_change() {
    let text = "🐾 let held = false;\r\n";
    assert_eq!(selection(text, [7, 11]).unwrap(), "held");
    assert_eq!(
        replacement(text, [7, 11], "🐾 let seen = false;\r\n").unwrap(),
        "seen"
    );
    assert!(replacement(text, [7, 11], "🐾 let seen = true;\r\n").is_err());
    assert!(replacement(text, [7, 11], text).is_err());
    for range in [[1, 3], [4, 1], [2, 400], [0, 1]] {
        assert!(selection(text, range).is_err());
    }
}

async fn peer(code: String, wrong: bool) {
    use ring::hmac;
    use tokio::net::TcpStream;
    let (port, key) = code.split_once('-').unwrap();
    let bytes = (0..key.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&key[i..i + 2], 16).unwrap())
        .collect::<Vec<_>>();
    let key = hmac::Key::new(hmac::HMAC_SHA256, &bytes);
    let mut stream = TcpStream::connect(("127.0.0.1", port.parse::<u16>().unwrap()))
        .await
        .unwrap();
    let mut salt = [23u8; 32];
    stream.write_all(&salt[..16]).await.unwrap();
    stream.read_exact(&mut salt[16..]).await.unwrap();
    let tag = |dir: u8, seq: u32, body: &[u8]| {
        let mut auth = hmac::Context::with_key(&key);
        auth.update(&[dir]);
        auth.update(&salt);
        auth.update(&seq.to_be_bytes());
        auth.update(body);
        auth.sign()
    };
    let mut body = br#"{"hello":"mika.1"}"#.to_vec();
    for seq in 0..100 {
        let mac = tag(if wrong { b'M' } else { b'I' }, seq, &body);
        stream.write_u32(body.len() as u32).await.unwrap();
        stream.write_all(&body).await.unwrap();
        stream.write_all(mac.as_ref()).await.unwrap();
        let Ok(n) = stream.read_u32().await else {
            return;
        };
        assert!(!wrong, "private data sent before authentication");
        let mut message = vec![0; n as usize];
        stream.read_exact(&mut message).await.unwrap();
        let mut proof = [0; 32];
        stream.read_exact(&mut proof).await.unwrap();
        assert_eq!(tag(b'M', seq + 1, &message).as_ref(), &proof);
        let request: Value = serde_json::from_slice(&message).unwrap();
        assert!(matches!(
            request["action"].as_str(),
            Some("read" | "ping" | "reveal")
        ));
        let mut reply = json!({
            "task": request["task"],
            "document": {
                "identity":{"product":"vscode","pid":123,"window":"w-42","root":request["root"],"path":request["path"]},
                "trusted":true,"dirty":true,"selection":[3,5],"version":17,
                "features":{"reveal":true,"edit":true,"diagnostics":true}
            }
        });
        if request["action"] == "read" {
            reply["text"] = json!("hi 🐱\n");
            reply["diagnostics"] = json!([{"line":1,"message":"missing semicolon","error":true}]);
        }
        body = serde_json::to_vec(&reply).unwrap();
    }
}

#[tokio::test]
async fn ide_bridge_authenticates_restricts_and_closes_on_stop() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("sample.ts");
    fs::write(&path, "hi\n").unwrap();
    let (orders, reviews) = open(temp.path()).await;
    let hub = IdeBridge::default();
    assert!(!reviews.has_editor(45, 0));
    let bad = hub.pair(reviews.clone(), 45, 0).await.unwrap();
    assert!(reviews.has_editor(45, 0));
    let rejected = tokio::spawn(peer(bad.code, true));
    tokio::time::timeout(std::time::Duration::from_secs(3), rejected)
        .await
        .unwrap()
        .unwrap();
    tokio::time::timeout(Duration::from_secs(3), async {
        while reviews.has_editor(45, 0) {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    let pair = hub.pair(reviews.clone(), 45, 0).await.unwrap();
    let connected = tokio::spawn(peer(pair.code, false));
    assert!(hub.status(45, &bad.id).is_err());
    let state = tokio::time::timeout(std::time::Duration::from_secs(3), async {
        loop {
            let status = hub.status(45, &pair.id).unwrap();
            if status.phase != Phase::Pairing {
                break status;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(state.phase, Phase::Active);
    let view = state.view.unwrap();
    assert_eq!(view.selected, "🐱");
    assert_eq!(view.diagnostics.len(), 1);
    assert!(view.document.dirty);
    assert!(reviews.has_editor(45, 0));
    assert!(hub.call(45, &pair.id, Action::Offer).await.is_err());
    assert!(hub
        .call(45, &pair.id, Action::Reveal { line: 1 })
        .await
        .is_ok());
    let updated = hub.call(45, &pair.id, Action::Import).await.unwrap();
    assert_eq!(updated.report.unwrap().files[0].editor, Some(17));
    assert_eq!(reviews.read(45, 0).unwrap().text, "hi 🐱\n");
    assert_eq!(fs::read_to_string(&path).unwrap(), "hi\n");
    assert_eq!(orders.stop_control(), 1);
    assert!(hub.status(45, &pair.id).is_err());
    assert!(hub.call(45, &pair.id, Action::Read).await.is_err());
    tokio::time::timeout(std::time::Duration::from_secs(3), connected)
        .await
        .unwrap()
        .unwrap();
    reviews.shutdown().await.unwrap();
}

/// Isolated test exercise. No production API accepts a proposed string.
struct Exercise;
impl Evidence for Exercise {
    fn verified(&self, target: &Target) -> Option<String> {
        ["const held = false;\n", "int held = 0;\n"]
            .into_iter()
            .find(|text| target.disk.sha256 == crate::document_probe::digest(text.as_bytes()))
            .map(|text| text.replace("held", "seen"))
    }
    fn current(&self, target: &Target, hash: &str) -> bool {
        self.verified(target)
            .is_some_and(|text| crate::document_probe::digest(text.as_bytes()) == hash)
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires an installed VS Code desktop host, a display and the built development extension"]
async fn ide_bridge_live_vscode_host() {
    let host = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../integrations/vscode/host.cjs");
    assert!(host.is_file());
    assert!(std::env::var_os("VSCODE_PATH").is_some());
    let root = tempfile::Builder::new()
        .prefix("mika-ide-host-")
        .tempdir()
        .unwrap();
    fs::create_dir(root.path().join("first")).unwrap();
    let path = root.path().join("first/sample.ts");
    let original = "const held = false;\n";
    fs::write(&path, original).unwrap();
    let (_owner, reviews) = open(root.path()).await;
    let hub = IdeBridge::default();
    let pair = hub
        .pair_with(reviews.clone(), 45, 0, Box::new(Exercise))
        .await
        .unwrap();
    let mut host = tokio::process::Command::new("node")
        .arg(host)
        .arg("--paired")
        .env("MIKA_FIXTURE", root.path())
        .env("MIKA_PAIR_CODE", pair.code)
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let state = tokio::time::timeout(std::time::Duration::from_secs(80), async {
        loop {
            let status = hub.status(45, &pair.id).unwrap();
            if status.phase != Phase::Pairing {
                break status;
            }
            assert!(
                host.try_wait().unwrap().is_none(),
                "editor host exited before pairing"
            );
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(state.phase, Phase::Active);
    let view = state.view.unwrap();
    assert_eq!(view.selected, "held");
    assert!(!view.document.dirty);
    assert!(view.diagnostics.iter().any(|d| d.line == 1 && d.error));
    hub.call(45, &pair.id, Action::Reveal { line: 2 })
        .await
        .unwrap();
    let offer = hub.call(45, &pair.id, Action::Offer).await.unwrap();
    let proposal = offer.status.view.unwrap().proposal.unwrap();
    assert_eq!(proposal.before, "held");
    assert_eq!(proposal.after, "seen");
    let answer = hub
        .call(
            45,
            &pair.id,
            Action::Apply {
                proposal: proposal.id.clone(),
            },
        )
        .await
        .unwrap();
    assert!(answer.status.view.unwrap().document.dirty);
    assert!(hub
        .call(
            45,
            &pair.id,
            Action::Apply {
                proposal: proposal.id
            }
        )
        .await
        .is_err());
    hub.call(45, &pair.id, Action::Import).await.unwrap();
    assert_eq!(reviews.read(45, 0).unwrap().text, "const seen = false;\n");
    hub.disconnect(45, &pair.id);
    assert!(
        tokio::time::timeout(std::time::Duration::from_secs(30), host.wait())
            .await
            .unwrap()
            .unwrap()
            .success()
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), original);
    reviews.shutdown().await.unwrap();
}

#[tokio::test]
async fn ide_solution_stack_matches_buffer_and_process_only() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("source.cpp");
    let original = "int held = 0;\n";
    fs::write(&path, original).unwrap();
    let (_owner, reviews) = open(root.path()).await;
    let target = reviews.ide_target(45, 0).unwrap();
    let document: Document = serde_json::from_value(json!({
        "identity": {"product":"visual_studio","pid":22,"window":"test","root":root.path(),"path":path,
            "solution": {"solution":root.path().join("Demo.sln"),"project":root.path().join("App.vcxproj"),
                "configuration":"Debug","platform":"x64","project_configuration":"Debug","project_platform":"x64","process":42}
        },
        "version":5,"dirty":false,"trusted":true,"selection":[4,8],"features":{"reveal":true}
    })).unwrap();
    let observe = |doc: Document, process, line, name| {
        let reply: wire::Reply = serde_json::from_value(json!({
            "task":"42.8","text":original,
            "stack":{"pid":process,"frames":[{"line":line,"name":name}]}
        }))
        .unwrap();
        Observed::read(&target, doc, reply)
    };
    let accepted = observe(document.clone(), 42, 1, "main").unwrap();
    assert_eq!(accepted.view.stack.unwrap().frames[0].name, "main");
    assert!(observe(document.clone(), 24, 1, "main").is_err());
    assert!(observe(document.clone(), 42, 9, "main").is_err());
    assert!(observe(document.clone(), 42, 1, "name\u{202e}").is_err());
    let mut dirty = document;
    dirty.dirty = true;
    assert!(observe(dirty, 42, 1, "main").is_err());
    reviews.shutdown().await.unwrap();
}

/// Use the real product adapter's protocol and session with a test editor.
/// This is independent of desktop-host acceptance on the target OS.
async fn paired_editor_contract(mut host: tokio::process::Command) {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("source.cpp");
    let original = "int held = 0;\n";
    fs::write(&path, original).unwrap();
    let (_owner, reviews) = open(root.path()).await;
    let hub = IdeBridge::default();
    let pair = hub
        .pair_with(reviews.clone(), 45, 0, Box::new(Exercise))
        .await
        .unwrap();
    let mut worker = host
        .arg("--paired")
        .env("MIKA_FIXTURE", root.path())
        .env("MIKA_PAIR_CODE", pair.code)
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let state = tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            let status = hub.status(45, &pair.id).unwrap();
            if status.phase != Phase::Pairing {
                break status;
            }
            assert!(
                worker.try_wait().unwrap().is_none(),
                "adapter test exited before pairing"
            );
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(state.phase, Phase::Active, "{:?}", state.reason);
    let view = state.view.unwrap();
    assert_eq!(view.selected, "held");
    hub.call(45, &pair.id, Action::Reveal { line: 1 })
        .await
        .unwrap();
    let offered = hub.call(45, &pair.id, Action::Offer).await.unwrap();
    let proposal = offered.status.view.unwrap().proposal.unwrap();
    assert_eq!(proposal.before, "held");
    assert_eq!(proposal.after, "seen");
    let answer = hub
        .call(
            45,
            &pair.id,
            Action::Apply {
                proposal: proposal.id,
            },
        )
        .await
        .unwrap();
    assert!(answer.status.view.unwrap().document.dirty);
    hub.call(45, &pair.id, Action::Import).await.unwrap();
    assert_eq!(reviews.read(45, 0).unwrap().text, "int seen = 0;\n");
    hub.disconnect(45, &pair.id);
    assert!(tokio::time::timeout(Duration::from_secs(10), worker.wait())
        .await
        .unwrap()
        .unwrap()
        .success());
    assert_eq!(fs::read_to_string(&path).unwrap(), original);
    reviews.shutdown().await.unwrap();
}

#[tokio::test]
#[ignore = "requires .NET 8 and the built portable Visual Studio adapter tests"]
async fn ide_bridge_visual_studio_contract() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../integrations/visualstudio/tests/bin/Debug/net8.0/SessionTests.dll");
    assert!(path.is_file());
    let mut host = tokio::process::Command::new("dotnet");
    host.arg(path);
    paired_editor_contract(host).await;
}

mod jetbrains;

mod fallback;
mod picker;

#[tokio::test]
async fn ide_dirty_pair_blocks_disk_transfer_even_after_contact_ends() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("sample.ts");
    fs::write(&path, "hi\n").unwrap();
    let (_owner, reviews) = open(temp.path()).await;
    let hub = IdeBridge::default();
    let pair = hub.pair(reviews.clone(), 45, 0).await.unwrap();
    let connected = tokio::spawn(peer(pair.code, false));
    tokio::time::timeout(Duration::from_secs(3), async {
        while hub.status(45, &pair.id).unwrap().phase == Phase::Pairing {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(
        hub.status(45, &pair.id)
            .unwrap()
            .view
            .unwrap()
            .document
            .dirty
    );
    assert!(hub.disconnect(45, &pair.id));
    tokio::time::timeout(Duration::from_secs(3), connected)
        .await
        .unwrap()
        .unwrap();
    assert!(reviews.has_editor(45, 0));
    assert!(reviews.resume_copy(45).unwrap().files[0].editor.is_none());
    reviews.shutdown().await.unwrap();
}

mod debug;
