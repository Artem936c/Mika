use super::*;
use crate::replay::driver::{dispatch, State, Surface};
use mika_core::{
    demo::{typed_step, Action, Role, Target},
    flow_repair::{Anchor, Control},
    work_order::{VisualOrder, WindowId, WorkOrders},
    EventBus,
};
use serde_json::json;
fn source() -> WindowSource {
    WindowSource {
        id: WindowId {
            handle: 12,
            pid: 75,
            started: 301,
        },
        process: "Table.exe".into(),
        title: "Budget".into(),
        display: [0, 0, 960, 800],
    }
}
fn allowed() -> (VisualOrder, OrderContext) {
    let orders = WorkOrders::new(EventBus::new(16));
    let active = orders.queue_local().visual("Report", true).unwrap();
    let owner = active.current().unwrap();
    assert!(owner.orders.allow_source(owner.stamp, source()));
    (active, owner)
}
fn flow(role: Role, action: Action, target: Target) -> FlowV1 {
    let mut params = vec![json!({"id":"p1","name":"Window","kind":"window","preset":null})];
    let value = if action == Action::Fill || target == Target::Month {
        params.push(json!({"id":"p2","name":"Value","kind":if target==Target::Month {"month"} else {"text"},"preset":null}));
        Some("p2")
    } else {
        None
    };
    let step = typed_step(1, role, action, target).unwrap();
    serde_json::from_value(json!({
        "v":1,"name":"Report","phrase":"","no_search":true,"first":"s1",
        "params":params,
        "nodes":[
          {"id":"s1","label":"","op":{"kind":"element","step":step,"window":"p1","value":value},"next":"s2","fallback":"stop"},
          {"id":"s2","label":"","op":{"kind":"do","job":"present","args":[]},"next":"end","fallback":"stop"}
        ]
    })).unwrap()
}
fn plan() -> Plan {
    Plan::new(&flow(Role::Edit, Action::Fill, Target::FileName)).unwrap()
}
fn one() -> Step {
    plan()
        .bind([("p2".into(), "report.xlsx".into())].into())
        .unwrap()
        .remove(0)
}
fn control(key: u64) -> Control {
    Control {
        key,
        role: Role::Edit,
        target: Target::FileName,
        month: None,
        enabled: true,
        visible: true,
        protected: false,
        region: [10, 20, 190, 46],
        anchor: Anchor::new("Table.exe", &key.to_string(), Role::Edit, Target::FileName),
    }
}
struct Desk {
    rows: Vec<Control>,
    state: State,
    window: WindowSource,
    writes: Vec<u64>,
    cut: bool,
    loses: bool,
    stop_on_read: Option<OrderContext>,
}
impl Default for Desk {
    fn default() -> Self {
        Self {
            rows: vec![control(7)],
            state: State::Text(String::new()),
            window: source(),
            writes: vec![],
            cut: false,
            loses: false,
            stop_on_read: None,
        }
    }
}
impl Surface for Desk {
    fn check(&self, _: &Operation) -> Result<WindowSource, Error> {
        Ok(self.window.clone())
    }
    fn scan(&mut self, _: &Operation) -> Result<(Vec<Control>, bool), Error> {
        Ok((self.rows.clone(), self.cut))
    }
    fn read(&self, _: u64, _: &Intent) -> Result<State, Error> {
        if let Some(ref c) = self.stop_on_read {
            c.orders.stop_control();
        }
        Ok(self.state.clone())
    }
    fn write(&mut self, key: u64, intent: &Intent, before: &State) -> bool {
        assert!(*before == self.state);
        self.writes.push(key);
        if !self.loses {
            self.state = match intent {
                Intent::Text(t) => State::Text(t.clone()),
                Intent::Select => State::Enabled(true),
                Intent::Set(on) => State::Enabled(*on),
                _ => panic!("no unsupported effects"),
            };
        }
        true
    }
}
fn see(desk: &mut Desk, owner: &OrderContext, step: &Step) -> Scan {
    let op = step.inspect(owner, &source()).unwrap();
    let Reply::Found(scan) = dispatch(op, desk).unwrap() else {
        panic!()
    };
    *scan
}
#[test]
fn moved_control_is_read_back_and_already_correct_value_is_not_written_twice() {
    let (_task, owner) = allowed();
    let mut desk = Desk::default();
    let seen = see(&mut desk, &owner, &one());
    assert_eq!(seen.found(), &Match::Exact(7));
    desk.window.display = [-1500, -200, 1200, 780];
    desk.rows[0].region = [-1410, 2, 216, 43];
    let pick = seen.choose(7).unwrap();
    assert!(matches!(
        dispatch(pick.apply(), &mut desk),
        Ok(Reply::Applied)
    ));
    assert!(matches!(
        dispatch(pick.apply(), &mut desk),
        Ok(Reply::Already)
    ));
    assert_eq!(desk.writes, [7]);
}
#[test]
fn ambiguity_is_not_resolved_by_order_or_last_position() {
    let (_task, owner) = allowed();
    let mut desk = Desk::default();
    let automatic = see(&mut desk, &owner, &one()).choose(7).unwrap();
    desk.rows.push(control(8));
    assert!(dispatch(automatic.apply(), &mut desk).is_err());
    let seen = see(&mut desk, &owner, &one());
    assert_eq!(seen.found(), &Match::Choose(vec![7, 8]));
    assert!(seen.choose(11).is_err());
    let second = seen.choose(8).unwrap();
    assert!(second.selection().can_remember());
    desk.rows.reverse();
    assert!(matches!(
        dispatch(second.apply(), &mut desk),
        Ok(Reply::Applied)
    ));
    assert_eq!(desk.writes, [8]);
}
#[test]
fn window_replaced_cut_password_stop_and_late_input_deny_every_write() {
    let (_task, owner) = allowed();
    let mut desk = Desk::default();
    let pick = see(&mut desk, &owner, &one()).choose(7).unwrap();
    desk.window.title = "Payroll".into();
    assert!(dispatch(pick.apply(), &mut desk).is_err());
    desk.window = source();
    desk.cut = true;
    assert!(dispatch(pick.apply(), &mut desk).is_err());
    desk.cut = false;
    desk.rows[0].protected = true;
    assert!(dispatch(pick.apply(), &mut desk).is_err());
    desk.rows[0].protected = false;
    desk.stop_on_read = Some(owner.clone());
    assert!(dispatch(pick.apply(), &mut desk).is_err());
    assert!(dispatch(pick.apply(), &mut desk).is_err());
    assert!(desk.writes.is_empty());
}
#[test]
fn nonempty_requires_owner_and_same_prior_value_even_after_approval() {
    let (_task, owner) = allowed();
    let mut desk = Desk {
        state: State::Text("draft".into()),
        ..Desk::default()
    };
    let pick = see(&mut desk, &owner, &one()).choose(7).unwrap();
    let Ok(Reply::Occupied(granted)) = dispatch(pick.apply(), &mut desk) else {
        panic!()
    };
    desk.state = State::Text("other".into());
    assert!(matches!(
        dispatch(granted.apply(), &mut desk),
        Ok(Reply::Occupied(_))
    ));
    assert!(desk.writes.is_empty());
    desk.state = State::Text("draft".into());
    assert!(matches!(
        dispatch(granted.apply(), &mut desk),
        Ok(Reply::Applied)
    ));
    assert_eq!(desk.writes, [7]);
}
#[test]
fn a_provider_reporting_success_with_no_change_is_uncertain_and_check_only_never_writes() {
    let (_task, owner) = allowed();
    let mut desk = Desk {
        loses: true,
        ..Desk::default()
    };
    let pick = see(&mut desk, &owner, &one()).choose(7).unwrap();
    assert!(matches!(
        dispatch(pick.apply(), &mut desk),
        Ok(Reply::Uncertain)
    ));
    assert!(matches!(
        dispatch(pick.verify(), &mut desk),
        Ok(Reply::Uncertain)
    ));
    desk.state = State::Text("report.xlsx".into());
    assert!(matches!(
        dispatch(pick.verify(), &mut desk),
        Ok(Reply::Already)
    ));
    assert_eq!(desk.writes, [7]);
}
#[test]
fn month_choice_rejects_partial_labels_and_ignores_wrong_months() {
    assert_eq!(month("Март"), Some(3));
    assert_eq!(month(" MARCH "), Some(3));
    assert_eq!(month("Март 2025"), None);
    assert_eq!(month("Month"), None);
    let p = Plan::new(&flow(Role::Item, Action::Choose, Target::Month)).unwrap();
    assert!(p.bind([("p2".into(), "13".into())].into()).is_err());
    let step = p
        .bind([("p2".into(), "3".into())].into())
        .unwrap()
        .remove(0);
    let mut desk = Desk {
        rows: vec![control(2), control(3)],
        state: State::Enabled(false),
        ..Desk::default()
    };
    for c in &mut desk.rows {
        c.month = Some(c.key as u8);
        c.role = Role::Item;
        c.target = Target::Month;
    }
    let (_task, owner) = allowed();
    let pick = see(&mut desk, &owner, &step).choose(3).unwrap();
    assert!(matches!(
        dispatch(pick.apply(), &mut desk),
        Ok(Reply::Applied)
    ));
    assert_eq!(desk.writes, [3]);
}
#[test]
fn unsupported_buttons_never_dispatch_and_unsafe_or_extra_inputs_are_rejected() {
    for text in [
        "",
        "  ",
        "a\nb",
        "..",
        "../path.xlsx",
        "C:\\test.txt",
        "a:ads",
        "awk\u{202e}p.exe",
        "nul.txt",
    ] {
        assert!(
            plan().bind([("p2".into(), text.into())].into()).is_err(),
            "{text:?}"
        );
    }
    assert!(plan()
        .bind(
            [
                ("p2".into(), "report.xlsx".into()),
                ("p1".into(), "HWND".into())
            ]
            .into()
        )
        .is_err());
    assert!(Plan::new(&flow(Role::Edit, Action::Fill, Target::Search)).is_err());
    assert!(Plan::new(&flow(Role::Button, Action::Press, Target::Unknown)).is_err());
    let step = Plan::new(&flow(Role::Button, Action::Press, Target::Save))
        .unwrap()
        .bind(BTreeMap::new())
        .unwrap()
        .remove(0);
    let (_task, owner) = allowed();
    let mut desk = Desk::default();
    desk.rows[0].target = Target::Save;
    desk.rows[0].role = Role::Button;
    let pick = see(&mut desk, &owner, &step).choose(7).unwrap();
    assert!(matches!(
        dispatch(pick.apply(), &mut desk),
        Ok(Reply::Manual)
    ));
    assert!(desk.writes.is_empty());
}
mod live {
    use super::*;
    use crate::replay::session::{Decision, Phase, Run, Runtime};
    use mika_core::{
        flow::Version,
        storage::Db,
        work_order::{current, WorkOrders},
    };
    struct Env {
        db: Db,
        desk: Desk,
        orders: WorkOrders,
        interrupt: bool,
        grab_at: std::cell::Cell<usize>,
        invalid: bool,
        files: Option<(std::path::PathBuf, std::path::PathBuf)>,
    }
    impl Runtime for Env {
        fn observe(&self, s: &WindowSource, _: DemoStep) -> Result<WindowSource, Error> {
            if self.invalid || s.id != self.desk.window.id {
                return Err(Error::Window);
            }
            Ok(self.desk.window.clone())
        }
        fn send(&mut self, op: Operation) -> Result<Reply, Error> {
            let ctx = current().unwrap();
            assert!(ctx.same_order(&op.order));
            let writing = op.writes();
            let reply = driver::perform(op, &mut self.desk)?;
            if self.interrupt && writing {
                self.interrupt = false;
                assert_eq!(self.orders.human_input(), 1);
            }
            Ok(reply)
        }
        fn db(&self) -> &Db {
            &self.db
        }
        fn copy_allowed(&self) -> bool {
            let left = self.grab_at.get();
            if left > 0 {
                self.grab_at.set(left - 1);
                if left == 1 {
                    assert_eq!(self.orders.human_input(), 1);
                }
            }
            !self.invalid
        }
        fn pick(
            &self,
            _: &OrderContext,
            _: copy::Mode,
            _: Option<&str>,
        ) -> Result<(std::path::PathBuf, std::path::PathBuf), copy::Error> {
            self.files.clone().ok_or(copy::Error::Cancelled)
        }
    }
    fn setup() -> (Env, Run, Version) {
        let env = Env {
            db: Db::open_in_memory().unwrap(),
            desk: Desk::default(),
            orders: WorkOrders::new(EventBus::new(16)),
            interrupt: false,
            grab_at: std::cell::Cell::new(0),
            invalid: false,
            files: None,
        };
        let f = flow(Role::Edit, Action::Fill, Target::FileName);
        let v = env.book().save(None, &f).unwrap();
        let run = Run::launch(
            &env,
            v,
            env.orders.queue_local(),
            [("p1".into(), source())].into(),
            [("p2".into(), "report.xlsx".into())].into(),
        )
        .unwrap();
        (env, run, v)
    }
    #[test]
    fn live_choice_is_local_to_this_version_and_remember_requires_explicit_permission() {
        for remember in [false, true] {
            let (mut env, mut run, v) = setup();
            let original = env.book().read(v).unwrap();
            env.desk.rows.push(control(9));
            let s = run.advance(&mut env, Decision::Next).unwrap();
            assert_eq!(s.phase, Phase::Choose);
            assert_eq!(s.choices.len(), 2);
            assert!(s.choices[1].remember);
            let payload = serde_json::to_string(&s).unwrap();
            assert!(
                !payload.contains("Budget")
                    && !payload.contains("xlsx")
                    && !payload.contains("anchor")
            );
            assert!(env.desk.writes.is_empty());
            let s = run
                .advance(
                    &mut env,
                    Decision::Choose {
                        number: 2,
                        remember,
                    },
                )
                .unwrap();
            assert_eq!(s.phase, Phase::Done);
            assert_eq!(s.verified, 1);
            assert_eq!(env.desk.writes, [9]);
            assert_eq!(s.version.revision, 1 + u32::from(remember));
            assert_eq!(
                env.book().history(v.id).unwrap().len(),
                1 + usize::from(remember)
            );
            assert_eq!(env.book().read(v).unwrap(), original);
            assert!(run.advance(&mut env, Decision::Next).is_err());
            run.finish();
            assert!(env.orders.active().is_empty());
        }
    }
    #[test]
    fn interrupted_after_effect_rebinds_after_monitor_change_and_verifies_without_repeating() {
        let (mut env, mut run, _) = setup();
        env.interrupt = true;
        assert_eq!(
            run.advance(&mut env, Decision::Next).unwrap().phase,
            Phase::Paused
        );
        env.desk.window.display = [-1450, -50, 1280, 960];
        assert_eq!(
            run.advance(&mut env, Decision::Resume).unwrap().phase,
            Phase::Done
        );
        assert_eq!(env.desk.writes, [7]);
    }
    #[test]
    fn stopped_changed_or_replaced_target_cannot_inherit_an_open_picker() {
        for case in 0..4 {
            let (mut env, mut run, v) = setup();
            env.desk.rows.push(control(8));
            assert_eq!(
                run.advance(&mut env, Decision::Next).unwrap().phase,
                Phase::Choose
            );
            match case {
                0 => {
                    env.orders.stop_control();
                }
                1 => {
                    let mut f = env.book().read(v).unwrap();
                    f.name.push('2');
                    env.book().save(Some(v), &f).unwrap();
                }
                2 => env.desk.window.title = "Different".into(),
                _ => env.invalid = true,
            }
            assert!(run
                .advance(
                    &mut env,
                    Decision::Choose {
                        number: 1,
                        remember: true
                    }
                )
                .is_err());
            assert!(env.desk.writes.is_empty());
            assert_eq!(
                env.book().history(v.id).unwrap().len(),
                1 + usize::from(case == 1)
            );
        }
    }
    #[test]
    fn after_uncertain_result_no_new_write_even_if_empty_until_verified() {
        let (mut env, mut run, _) = setup();
        env.desk.loses = true;
        assert_eq!(
            run.advance(&mut env, Decision::Next).unwrap().phase,
            Phase::Uncertain
        );
        env.desk.loses = false;
        assert_eq!(
            run.advance(&mut env, Decision::Verify).unwrap().phase,
            Phase::Uncertain
        );
        env.desk.state = State::Text("report.xlsx".into());
        assert_eq!(
            run.advance(&mut env, Decision::Verify).unwrap().phase,
            Phase::Done
        );
        assert_eq!(env.desk.writes, [7]);
    }
    #[test]
    fn intervening_owner_edit_requires_another_consent_no_mutation_on_wrong_decision() {
        let (mut env, mut run, _) = setup();
        env.desk.state = State::Text("one".into());
        assert_eq!(
            run.advance(&mut env, Decision::Next).unwrap().phase,
            Phase::Occupied
        );
        env.desk.state = State::Text("two".into());
        assert_eq!(
            run.advance(&mut env, Decision::Replace).unwrap().phase,
            Phase::Occupied
        );
        assert!(env.desk.writes.is_empty());
        assert_eq!(
            run.advance(&mut env, Decision::Replace).unwrap().phase,
            Phase::Done
        );
        assert_eq!(env.desk.writes, [7]);
    }
    #[test]
    fn pick_ticket_rotates_after_each_step_and_cannot_be_replayed_or_revived() {
        use crate::replay::host::Host;
        let (mut env, run, v) = setup();
        drop(run);
        let host = Host::default();
        let picker = host
            .open(v, env.orders.queue_local(), vec![source()])
            .unwrap();
        let token = picker.choices[0].token;
        let start = host
            .begin(
                &env,
                picker.session,
                picker.turn,
                [("p1".into(), token)].into(),
                [("p2".into(), "report.xlsx".into())].into(),
            )
            .unwrap();
        assert_eq!(start.view.as_ref().unwrap().phase, Phase::Ready);
        assert_eq!(env.orders.active().len(), 1);
        assert!(host
            .advance(&mut env, picker.session, picker.turn, Decision::Next)
            .is_err());
        let finish = host
            .advance(&mut env, start.session, start.turn, Decision::Next)
            .unwrap();
        assert_eq!(finish.view.unwrap().phase, Phase::Done);
        assert_eq!(env.desk.writes, [7]);
        assert!(env.orders.active().is_empty());
        assert!(host
            .advance(&mut env, start.session, start.turn, Decision::Next)
            .is_err());
        let second = host
            .open(v, env.orders.queue_local(), vec![source()])
            .unwrap();
        assert!(host
            .begin(
                &env,
                second.session,
                second.turn,
                [("p1".into(), token)].into(),
                [("p2".into(), "x".into())].into()
            )
            .is_err());
        let third = host
            .open(v, env.orders.queue_local(), vec![source()])
            .unwrap();
        let start = host
            .begin(
                &env,
                third.session,
                third.turn,
                [("p1".into(), third.choices[0].token)].into(),
                [("p2".into(), "second.xlsx".into())].into(),
            )
            .unwrap();
        assert!(!host.close(picker.session));
        assert!(host.close(start.session));
        assert!(env.orders.active().is_empty());
        assert!(host
            .advance(&mut env, start.session, start.turn, Decision::Next)
            .is_err());
        assert_eq!(env.desk.writes, [7]);
    }
    #[test]
    fn handoff_checks_real_copy_without_treating_an_unsupported_press_as_verified() {
        for choice in 0..3 {
            let (mut env, run, _) = setup();
            drop(run);
            let folder = tempfile::tempdir().unwrap();
            let from = folder.path().join("ledger.csv");
            let to = folder.path().join("result.csv");
            std::fs::write(&from, b"q,123").unwrap();
            env.files = Some((from.clone(), to.clone()));
            let def = flow(Role::Button, Action::Press, Target::SaveCopy);
            env.desk.rows[0].role = Role::Button;
            env.desk.rows[0].target = Target::SaveCopy;
            let v = env.book().save(None, &def).unwrap();
            let mut run = Run::launch(
                &env,
                v,
                env.orders.queue_local(),
                [("p1".into(), source())].into(),
                BTreeMap::new(),
            )
            .unwrap();
            let before = run.advance(&mut env, Decision::Next).unwrap();
            assert!(before.can_copy);
            assert_eq!(before.phase, Phase::Manual);
            let result = match choice {
                0 => {
                    let preview = run.advance(&mut env, Decision::PrepareCopy).unwrap();
                    assert_eq!(preview.phase, Phase::Review);
                    assert!(!to.exists());
                    assert_eq!(preview.copy.unwrap().bytes, 5);
                    run.advance(&mut env, Decision::Publish).unwrap()
                }
                1 => {
                    std::fs::copy(&from, &to).unwrap();
                    env.desk.window.title = "File dialog closed".into();
                    run.advance(&mut env, Decision::VerifyCopy).unwrap()
                }
                _ => {
                    run.advance(&mut env, Decision::PrepareCopy).unwrap();
                    run.advance(&mut env, Decision::DiscardCopy).unwrap();
                    assert!(!to.exists());
                    run.advance(&mut env, Decision::ManualDone).unwrap()
                }
            };
            assert_eq!(result.phase, Phase::Done);
            assert!(env.desk.writes.is_empty());
            assert_eq!(result.verified, usize::from(choice != 2));
            assert_eq!(result.manual, usize::from(choice == 2));
            if choice != 2 {
                assert_eq!(result.saved.unwrap().reused, choice == 1);
                assert_eq!(std::fs::read(&to).unwrap(), b"q,123");
            }
        }
    }
    #[test]
    fn selection_disappears_before_an_effect_and_new_choice_needs_fresh_consent() {
        let (mut env, mut run, v) = setup();
        env.desk.rows.push(control(9));
        assert_eq!(
            run.advance(&mut env, Decision::Next).unwrap().phase,
            Phase::Choose
        );
        env.desk.rows[1] = control(11);
        let res = run
            .advance(
                &mut env,
                Decision::Choose {
                    number: 2,
                    remember: true,
                },
            )
            .unwrap();
        assert!(!res.checking);
        assert_eq!(res.phase, Phase::Missing);
        assert!(env.desk.writes.is_empty());
        assert_eq!(
            run.advance(&mut env, Decision::Retry).unwrap().phase,
            Phase::Choose
        );
        let end = run
            .advance(
                &mut env,
                Decision::Choose {
                    number: 2,
                    remember: false,
                },
            )
            .unwrap();
        assert_eq!(end.phase, Phase::Done);
        assert_eq!(end.version, v);
        assert_eq!(env.desk.writes, [11]);
    }
    #[test]
    fn permission_to_remember_survives_rechecking_same_occupied_field() {
        let (mut env, mut run, v) = setup();
        env.desk.rows.push(control(9));
        env.desk.state = State::Text("Keep until confirmed".into());
        assert_eq!(
            run.advance(&mut env, Decision::Next).unwrap().phase,
            Phase::Choose
        );
        assert_eq!(
            run.advance(
                &mut env,
                Decision::Choose {
                    number: 2,
                    remember: true
                }
            )
            .unwrap()
            .phase,
            Phase::Occupied
        );
        env.desk.state = State::Text("Another value".into());
        assert_eq!(
            run.advance(&mut env, Decision::Replace).unwrap().phase,
            Phase::Occupied
        );
        assert_eq!(env.book().history(v.id).unwrap().len(), 1);
        let end = run.advance(&mut env, Decision::Replace).unwrap();
        assert_eq!(end.phase, Phase::Done);
        assert_eq!(end.version.revision, 2);
        assert_eq!(env.desk.writes, [9]);
    }
    #[test]
    fn input_during_publication_pauses_then_requires_manual_evidence_after_attempt() {
        for at in [2, 5, 6] {
            let (mut env, run, _) = setup();
            drop(run);
            let dir = tempfile::tempdir().unwrap();
            let from = dir.path().join("Original.md");
            let to = dir.path().join("Result.md");
            std::fs::write(&from, b"Note").unwrap();
            env.files = Some((from.clone(), to.clone()));
            env.desk.rows[0].role = Role::Button;
            env.desk.rows[0].target = Target::SaveCopy;
            let v = env
                .book()
                .save(None, &flow(Role::Button, Action::Press, Target::SaveCopy))
                .unwrap();
            let mut run = Run::launch(
                &env,
                v,
                env.orders.queue_local(),
                [("p1".into(), source())].into(),
                BTreeMap::new(),
            )
            .unwrap();
            assert_eq!(
                run.advance(&mut env, Decision::Next).unwrap().phase,
                Phase::Manual
            );
            assert_eq!(
                run.advance(&mut env, Decision::PrepareCopy).unwrap().phase,
                Phase::Review
            );
            env.grab_at.set(at);
            let interrupted = run.advance(&mut env, Decision::Publish).unwrap();
            assert_eq!(interrupted.phase, Phase::Paused);
            assert!(interrupted.copy.is_none());
            assert_eq!(to.exists(), at == 6);
            let after = run.advance(&mut env, Decision::Resume).unwrap();
            assert_eq!(after.phase, Phase::Manual);
            if at >= 5 {
                assert_eq!(after.copy_error, Some(copy::Error::Uncertain));
                assert!(run.advance(&mut env, Decision::PrepareCopy).is_err());
                let proof = run.advance(&mut env, Decision::VerifyCopy).unwrap();
                if at == 6 {
                    assert_eq!(proof.phase, Phase::Done);
                    assert!(proof.saved.unwrap().reused);
                    continue;
                }
                assert_eq!(proof.copy_error, Some(copy::Error::Gone));
                assert!(proof.verify_only);
                assert!(run.advance(&mut env, Decision::PrepareCopy).is_err());
            }
            std::fs::copy(&from, &to).unwrap();
            assert_eq!(
                run.advance(&mut env, Decision::VerifyCopy).unwrap().phase,
                Phase::Done
            );
            assert!(env.desk.writes.is_empty());
        }
    }
    #[test]
    fn verify_after_restart_needs_fresh_dialogs_and_no_replay_of_window_steps() {
        use crate::replay::host::Host;
        let (mut env, run, _) = setup();
        drop(run);
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("Report.txt");
        let to = dir.path().join("Complete.txt");
        std::fs::write(&from, b"2026").unwrap();
        env.files = Some((from.clone(), to.clone()));
        env.invalid = false;
        let v = env
            .book()
            .save(None, &flow(Role::Button, Action::Press, Target::Save))
            .unwrap();
        let host = Host::default();
        let one = host.open(v, env.orders.queue_local(), vec![]).unwrap();
        assert!(matches!(
            host.verify(&env, one.session, one.turn, "s1"),
            Err(copy::Error::Gone)
        ));
        assert!(!to.exists());
        assert!(host.verify(&env, one.session, one.turn, "s1").is_err());
        assert!(env.orders.active().is_empty());
        std::fs::copy(&from, &to).unwrap();
        let next = host.open(v, env.orders.queue_local(), vec![]).unwrap();
        assert!(
            host.verify(&env, next.session, next.turn, "s1")
                .unwrap()
                .reused
        );
        assert!(env.orders.active().is_empty());
        assert!(env.desk.writes.is_empty());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
    }
}
