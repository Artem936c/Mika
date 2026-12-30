//! Real unsaved buffer and targeted undo. All Ex commands and text are
//! fixed test literals. Nothing from a document is evaluated as a command.
use super::*;
use std::{
    fs,
    io::Write,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

struct Vim {
    child: Child,
    root: tempfile::TempDir,
    serial: usize,
}
impl Drop for Vim {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Vim {
    fn start() -> Self {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("synthetic.txt"), BODY).unwrap();
        let child = Command::new("/usr/bin/vim.tiny")
            .current_dir(root.path())
            .env_clear()
            .env("HOME", root.path())
            .env("LANG", "C.UTF-8")
            .env("TERM", "dumb")
            .args([
                "-N",
                "-Nu",
                "NONE",
                "-i",
                "NONE",
                "-n",
                "--noplugin",
                "-es",
                "-c",
                "set nomodeline noexrc noautowrite",
                "synthetic.txt",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        Self {
            root,
            child,
            serial: 0,
        }
    }
    fn input(&mut self, data: &[u8]) -> Result<()> {
        let stdin = self.child.stdin.as_mut().ok_or(Error::Unavailable)?;
        stdin
            .write_all(data)
            .and_then(|_| stdin.flush())
            .map_err(|_| Error::Unavailable)
    }
}
impl Bridge for Vim {
    fn app(&self) -> App {
        // The test adapter exercises the selection-only mode.
        App::Notepad
    }
    fn read(&mut self) -> Result<Version> {
        self.serial += 1;
        let name = format!("probe{}.txt", self.serial);
        self.input(format!("w! {name}\n").as_bytes())?;
        let until = Instant::now() + Duration::from_secs(5);
        loop {
            if let Ok(text) = fs::read_to_string(self.root.path().join(&name)) {
                if text.ends_with('\n') && text.lines().count() == 4 {
                    let mut v = opened();
                    v.window.pid = self.child.id();
                    v.selection = Some(at(&text, text.lines().nth(1).unwrap()));
                    v.text = text;
                    return Ok(v);
                }
            }
            if Instant::now() > until || self.child.try_wait().ok().flatten().is_some() {
                return Err(Error::Unavailable);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    fn inspect(&mut self, _: Span) -> Result<Seal> {
        Ok(plain())
    }
    fn write(&mut self, change: &Change, authorize: &mut Authorize<'_>) -> Result<()> {
        let now = self.read()?;
        if Some(change.range) != now.selection {
            return Err(Error::Manual);
        }
        let input = match (change.before.as_str(), change.after.as_str()) {
            (TERM, LATER) => b"2c\n2.1 10 calendar days\n.\n".as_slice(),
            (LATER, TERM) => b"2c\n2.1 5 working days\n.\n",
            _ => return Err(Error::Invalid),
        };
        authorize(&now, &plain())?;
        self.input(input)
    }
}

#[test]
#[ignore = "starts /usr/bin/vim.tiny on a new synthetic file only"]
fn a_live_editor_keeps_manual_notes_and_never_saves_over_the_source() {
    let mut session = Session::open(Vim::start()).unwrap();
    let first = session
        .step(session.view().revision, propose(), ALLOW)
        .unwrap();
    session.bridge.input(b"4c\n4.1 User note\n.\n").unwrap();
    let pause = session.step(first.revision, apply(), ALLOW).unwrap();
    assert_eq!(pause.stage, Stage::Paused);
    let next = session.step(pause.revision, Step::Continue, ALLOW).unwrap();
    assert!(next.rebased);
    let applied = session.step(next.revision, apply(), ALLOW).unwrap();
    assert_eq!(applied.stage, Stage::Applied);
    assert_eq!(
        session.bridge.read().unwrap().text,
        BODY.replace(TERM, LATER).replace("Note", "User note")
    );
    session
        .bridge
        .input(b"4c\n4.1 User note again\n.\n")
        .unwrap();
    let undo = session.step(applied.revision, Step::Undo, ALLOW).unwrap();
    assert!(undo.undo && undo.rebased);
    assert_eq!(
        session.step(undo.revision, apply(), ALLOW).unwrap().stage,
        Stage::Undone
    );
    assert_eq!(
        session.bridge.read().unwrap().text,
        BODY.replace("Note", "User note again")
    );
    assert_eq!(
        fs::read_to_string(session.bridge.root.path().join("synthetic.txt")).unwrap(),
        BODY
    );
    assert!(session.bridge.child.try_wait().unwrap().is_none());
    session.bridge.input(b"q!\n").unwrap();
}
