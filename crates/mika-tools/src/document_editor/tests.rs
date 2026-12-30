use super::*;
use mika_core::work_order::WindowId;
const TERM: &str = "2.1 5 working days";
const LATER: &str = "2.1 10 calendar days";
const BODY: &str = "1. First\n2.1 5 working days\n3.2 96 200 RUB\n4.1 Note\n";
const ALLOW: &dyn Fn() -> Result<()> = &|| Ok(());

fn at(text: &str, piece: &str) -> Span {
    let prefix = text.split_once(piece).unwrap().0;
    let start = prefix.encode_utf16().count();
    Span {
        start,
        end: start + piece.encode_utf16().count(),
    }
}
fn opened() -> Version {
    Version {
        window: WindowId {
            handle: 1,
            pid: 2,
            started: 3,
        },
        document: 4,
        element: 5,
        text: BODY.into(),
        selection: Some(at(BODY, TERM)),
        modified: State::Yes,
        autosave: State::No,
    }
}
fn plain() -> Seal {
    Seal {
        place: Place::Line { line: 2 },
        attributes: vec!["plain".into()],
    }
}
struct Fixture {
    state: Version,
    seal: Seal,
    writes: usize,
    race: bool,
    dropped: bool,
    damage: bool,
    unavailable: bool,
    selection_only: bool,
    interruption: Option<Box<dyn FnMut()>>,
    during_readback: Option<Box<dyn FnOnce()>>,
}
impl Fixture {
    fn new() -> Self {
        Self {
            state: opened(),
            seal: plain(),
            writes: 0,
            race: false,
            dropped: false,
            damage: false,
            unavailable: false,
            selection_only: false,
            interruption: None,
            during_readback: None,
        }
    }
}
impl Bridge for Fixture {
    fn app(&self) -> App {
        if self.selection_only {
            App::Notepad
        } else {
            App::Word
        }
    }
    fn read(&mut self) -> Result<Version> {
        if self.writes > 0 {
            if let Some(call) = self.during_readback.take() {
                call()
            }
        }
        if self.unavailable {
            return Err(Error::Unavailable);
        }
        Ok(self.state.clone())
    }
    fn inspect(&mut self, range: Span) -> Result<Seal> {
        range.slice(&self.state.text).ok_or(Error::Selection)?;
        Ok(self.seal.clone())
    }
    fn write(&mut self, change: &Change, authorize: &mut Authorize<'_>) -> Result<()> {
        if self.race {
            self.state.selection = None
        }
        if let Some(mut interrupt) = self.interruption.take() {
            interrupt()
        }
        authorize(&self.state, &self.seal)?;
        self.writes += 1;
        let patch =
            preview_patch(&self.state, change, &self.state).map_err(|_| Error::Selection)?;
        self.state.text = patch.expected;
        self.state.selection = None;
        if self.damage {
            self.state.text = self.state.text.replace("96 200", "98 200")
        }
        if self.dropped {
            self.unavailable = true;
            return Err(Error::Unavailable);
        }
        Ok(())
    }
}
fn start() -> Session<Fixture> {
    Session::open(Fixture::new()).unwrap()
}
fn propose() -> Step {
    Step::Preview {
        after: LATER.to_owned(),
    }
}
fn apply() -> Step {
    Step::Insert {
        accept_autosave: false,
    }
}
fn act(session: &mut Session<Fixture>, step: Step) -> View {
    session.step(session.view().revision, step, ALLOW).unwrap()
}

#[test]
fn pause_rebase_and_undo_only_mikas_change() {
    let mut session = start();
    let first = act(&mut session, propose());
    assert_eq!(first.stage, Stage::Review);
    assert_eq!(first.before, TERM);
    assert_eq!(first.after.as_deref(), Some(LATER));
    session.bridge.state.text.insert_str(0, "Memo\n");
    let paused = act(&mut session, apply());
    assert_eq!(paused.stage, Stage::Paused);
    assert!(session.fragment(paused.revision, Fragment::Before).is_err());
    assert_eq!(session.bridge.writes, 0);
    let second = act(&mut session, Step::Continue);
    assert_eq!(second.stage, Stage::Review);
    assert!(second.rebased && second.range.start > first.range.start);
    assert!(matches!(
        session.step(first.revision, apply(), ALLOW),
        Err(Error::Stale)
    ));
    assert_eq!(act(&mut session, apply()).stage, Stage::Applied);
    session.bridge.state.text.push_str("User note\n");
    let undo = act(&mut session, Step::Undo);
    assert!(undo.undo && undo.rebased);
    assert_eq!(undo.before, LATER);
    assert_eq!(undo.after.as_deref(), Some(TERM));
    assert_eq!(act(&mut session, apply()).stage, Stage::Undone);
    assert_eq!(
        session.bridge.state.text,
        format!("Memo\n{BODY}User note\n")
    );
    assert!(session
        .step(session.view().revision, Step::Undo, ALLOW)
        .is_err());
    assert_eq!(session.bridge.writes, 2);
}

#[test]
fn revised_target_displays_three_versions_without_a_second_write() {
    let mut session = start();
    act(&mut session, propose());
    act(&mut session, apply());
    session.bridge.state.text = session
        .bridge
        .state
        .text
        .replace("10 calendar", "12 calendar")
        .replace("4.1 Note", "4.1 Manual note");
    let conflict = act(&mut session, Step::Undo);
    assert_eq!(conflict.stage, Stage::Conflict);
    assert_eq!(conflict.before, LATER);
    assert_eq!(conflict.after.as_deref(), Some(TERM));
    assert_eq!(conflict.current.as_deref(), Some("2.1 12 calendar days"));
    assert_eq!(
        session
            .fragment(conflict.revision, Fragment::Proposal)
            .unwrap(),
        TERM
    );
    assert!(session.step(conflict.revision, apply(), ALLOW).is_err());
    assert_eq!(session.bridge.writes, 1);
    assert!(session.bridge.state.text.contains("12 calendar days"));
}

#[test]
fn an_ambiguous_clause_cannot_be_offered_as_the_current_version() {
    let mut session = start();
    act(&mut session, propose());
    act(&mut session, apply());
    session.bridge.state.text = session
        .bridge
        .state
        .text
        .replace("10 calendar", "12 calendar");
    session
        .bridge
        .state
        .text
        .push_str("2.1 copy with another change\n");
    let conflict = act(&mut session, Step::Undo);
    assert_eq!(conflict.stage, Stage::Conflict);
    assert_eq!(conflict.current, None);
    assert_eq!(session.bridge.writes, 1);
}

#[test]
fn source_or_autosave_changes_cannot_reuse_consent() {
    for state in [State::Yes, State::Unknown] {
        let mut session = start();
        act(&mut session, propose());
        session.bridge.state.autosave = state;
        assert_eq!(act(&mut session, apply()).stage, Stage::Paused);
        let warning = act(&mut session, Step::Continue);
        assert_eq!(warning.autosave, state);
        assert!(matches!(
            session.step(warning.revision, apply(), ALLOW),
            Err(Error::Autosave)
        ));
        assert_eq!(session.bridge.writes, 0);
        assert_eq!(
            act(
                &mut session,
                Step::Insert {
                    accept_autosave: true
                }
            )
            .stage,
            Stage::Applied
        );
        session.bridge.state.document += 1;
        let lost = act(&mut session, Step::Undo);
        assert_eq!(lost.stage, Stage::Detached);
        assert_eq!(
            session.fragment(lost.revision, Fragment::Proposal).unwrap(),
            TERM
        );
        assert_eq!(session.bridge.writes, 1);
    }
}

#[test]
fn intervening_selection_style_and_escape_are_checked_at_publication() {
    let mut session = start();
    act(&mut session, propose());
    session.bridge.race = true;
    assert_eq!(act(&mut session, apply()).stage, Stage::Paused);
    assert_eq!(session.bridge.writes, 0);
    session.bridge.race = false;
    act(&mut session, Step::Continue);
    session.bridge.seal.attributes.push("italic".into());
    assert_eq!(act(&mut session, apply()).stage, Stage::Paused);
    assert_eq!(session.bridge.writes, 0);
    let latest = act(&mut session, Step::Continue);
    let calls = std::cell::Cell::new(0);
    let cut_off = || {
        calls.set(calls.get() + 1);
        if calls.get() >= 2 {
            Err(Error::Stopped)
        } else {
            Ok(())
        }
    };
    assert!(matches!(
        session.step(latest.revision, apply(), &cut_off),
        Err(Error::Stopped)
    ));
    assert_eq!(session.bridge.writes, 0);
    assert_eq!(session.bridge.state.text, BODY);
}

#[test]
fn uncertain_replies_are_verified_by_reading_never_by_retrying() {
    let mut session = start();
    act(&mut session, propose());
    session.bridge.dropped = true;
    let unknown = act(&mut session, apply());
    assert_eq!(unknown.stage, Stage::Unverified);
    assert!(session
        .fragment(unknown.revision, Fragment::Proposal)
        .is_err());
    assert!(session.step(unknown.revision, apply(), ALLOW).is_err());
    session.bridge.unavailable = false;
    assert_eq!(act(&mut session, Step::Verify).stage, Stage::Applied);
    assert_eq!(session.bridge.writes, 1);
    let mut session = start();
    act(&mut session, propose());
    session.bridge.damage = true;
    assert_eq!(act(&mut session, apply()).stage, Stage::Unverified);
    assert_eq!(act(&mut session, Step::Verify).stage, Stage::Unverified);
    assert_eq!(session.bridge.writes, 1);
}

#[test]
fn compact_a_selected_paragraph_preserving_duplicates_fields_and_facts() {
    let mut bridge = Fixture::new();
    let original = "На данный момент скидка 15 % не действует. Подробнее https://example.org.";
    bridge.state.text = format!("{original}\rВторая глава\r{original}\rСноска\u{2}.");
    let pos = bridge.state.text.rfind(original).unwrap();
    let start = bridge.state.text[..pos].encode_utf16().count();
    bridge.state.selection = Some(Span {
        start,
        end: start + original.encode_utf16().count() + 1,
    });
    let mut session = Session::open(bridge).unwrap();
    let pending = act(&mut session, Step::Shorten);
    assert_eq!(pending.before, original);
    assert_eq!(
        pending.after.as_deref(),
        Some("Сейчас скидка 15 % не действует. Подробнее https://example.org.")
    );
    assert_eq!(act(&mut session, apply()).stage, Stage::Applied);
    let text = &session.bridge.state.text;
    assert!(text.starts_with(original));
    assert!(text.ends_with("https://example.org.\rСноска\u{2}."));
    assert_eq!(text.matches("15 %").count(), 2);
}

#[test]
fn refuse_unbounded_or_structured_selection_and_multiline_replacements() {
    for invalid in [
        "\r",
        "\n",
        "Text\u{2}",
        "A\tB",
        "\u{202e}abc",
        &"x".repeat(8001),
    ] {
        let mut bridge = Fixture::new();
        bridge.state.text = invalid.into();
        bridge.state.selection = Some(Span {
            start: 0,
            end: invalid.encode_utf16().count(),
        });
        assert!(Session::open(bridge).is_err());
        let mut session = start();
        assert!(session
            .step(
                session.view().revision,
                Step::Preview {
                    after: invalid.into()
                },
                ALLOW
            )
            .is_err());
        assert_eq!(session.bridge.writes, 0);
    }
}

#[cfg(target_os = "linux")]
mod vim;

#[test]
fn a_selection_only_control_needs_explicit_reselection_for_undo() {
    let mut bridge = Fixture::new();
    bridge.selection_only = true;
    let mut s = Session::open(bridge).unwrap();
    act(&mut s, propose());
    act(&mut s, apply());
    let pause = act(&mut s, Step::Undo);
    assert_eq!(pause.stage, Stage::Paused);
    assert_eq!(pause.reason, Some(Error::Reselect));
    assert_eq!(s.bridge.writes, 1);
    s.bridge.state.selection = Some(at(&s.bridge.state.text, LATER));
    assert_eq!(act(&mut s, Step::Continue).stage, Stage::Review);
    assert_eq!(act(&mut s, apply()).stage, Stage::Undone);
    assert_eq!(s.bridge.state.text, BODY);
}

#[test]
fn listed_programs_are_constrained_to_native_installations_and_text_cells_stay_literal() {
    let roots = [
        "C:\\Program Files",
        "C:\\Program Files (x86)",
        "C:\\Windows",
    ];
    for (app, path) in [
        (
            App::Word,
            r"C:\Program Files\Microsoft Office\root\Office16\WINWORD.EXE",
        ),
        (
            App::Excel,
            r"c:\Program Files (x86)\Microsoft Office\Office15\EXCEL.EXE",
        ),
        (
            App::PowerPoint,
            r"C:\Program Files\Microsoft Office\root\Office16\POWERPNT.EXE",
        ),
        (App::Notepad, r"C:\Windows\System32\notepad.exe"),
        (
            App::Notepad,
            r"C:\Program Files\WindowsApps\Microsoft.WindowsNotepad_11_x64__8wekyb3d8bbwe\Notepad\Notepad.exe",
        ),
    ] {
        assert!(app.accepts(path, &roots));
    }
    for path in [
        r"C:\Program Files 2\Microsoft Office\root\Office16\WINWORD.EXE",
        r"C:\Users\Test\WINWORD.EXE",
        r"C:\Program Files\Microsoft Office\..\fake\WINWORD.EXE",
        r"C:\Windows\WINWORD.EXE",
        r"\\server\Program Files\Microsoft Office\WINWORD.EXE",
        r"C:\Program Files\Microsoft Office\root\Office16\EXCEL.EXE",
    ] {
        assert!(!App::Word.accepts(path, &roots));
    }
    for text in [
        "=1+1",
        " +1",
        "@A2",
        "'text",
        "\u{a0}-1",
        "=http://local.test",
    ] {
        assert!(!App::Excel.allows(text))
    }
    assert!(App::Excel.allows("96 200 RUB"));
    assert!(App::Word.allows("-1"));
}

mod control;

#[test]
fn no_automation_member_path_or_original_version_is_accepted_over_ipc() {
    for request in [
        r#"{"kind":"insert","accept_autosave":true,"path":"another.txt"}"#,
        r#"{"kind":"insert","accept_autosave":true,"after":"other"}"#,
        r#"{"kind":"preview","after":"new","before":"not real"}"#,
        r#"{"kind":"preview","after":"new","member":"Run"}"#,
        r#"{"kind":"member","name":"Run"}"#,
    ] {
        assert!(serde_json::from_str::<Step>(request).is_err());
    }
    let mut s = start();
    let view = act(&mut s, propose());
    let fields = serde_json::to_string(&view).unwrap();
    for secret in [
        "window",
        "handle",
        "started",
        "96 200 RUB",
        "4.1 Note",
        "1. First",
    ] {
        assert!(!fields.contains(secret));
    }
}

#[test]
fn loss_of_the_editor_and_manual_formatting_do_not_expose_a_second_insertion() {
    let mut s = start();
    act(&mut s, propose());
    act(&mut s, apply());
    s.bridge.seal.attributes.push("italic".into());
    let revision = act(&mut s, Step::Undo);
    assert_eq!(revision.stage, Stage::Conflict);
    assert!(s.step(revision.revision, apply(), ALLOW).is_err());
    assert_eq!(s.bridge.writes, 1);
    let mut s = start();
    let proposal = act(&mut s, propose());
    s.bridge.unavailable = true;
    let detached = act(&mut s, apply());
    assert_eq!(detached.stage, Stage::Detached);
    assert_eq!(
        s.fragment(detached.revision, Fragment::Before).unwrap(),
        TERM
    );
    assert!(s.fragment(proposal.revision, Fragment::Proposal).is_err());
    assert_eq!(s.bridge.writes, 0);
}
