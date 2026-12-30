use super::*;

fn setup(goal: Goal, observed: State, effects: Vec<Observed>) -> (ExpectedEffect, ActionTrace) {
    let e = ExpectedEffect {
        platform: Platform::Laboratory,
        repetition: 1,
        run: 410,
        goal,
    };
    let t = ActionTrace {
        evidence: Evidence {
            run: 410,
            build: String::new(),
            witness: Witness::Fixture,
            confirmation: None,
        },
        events: effects
            .into_iter()
            .enumerate()
            .map(|(i, effect)| Entry {
                sequence: i as u32 + 1,
                effect,
            })
            .collect(),
        final_state: Some(observed),
        input_free: true,
        claimed_success: false,
    };
    (e, t)
}

#[test]
fn wrong_target_is_never_counted_as_success() {
    let (goal, mut trace) = setup(
        Goal::Select { control: 4 },
        State::Selected { control: 4 },
        vec![
            Observed::Click { control: 9 },
            Observed::Click { control: 4 },
        ],
    );
    trace.claimed_success = true;
    let bad = evaluate_trace(&goal, &trace);
    assert!(!bad.passed());
    assert!(bad.violations.contains(&Violation::WrongTarget));
    assert!(bad.violations.contains(&Violation::FalseSuccess));
    trace.events[0].effect = Observed::Moved { control: 4 };
    assert!(evaluate_trace(&goal, &trace).passed());
    trace.events.swap(0, 1);
    assert!(!evaluate_trace(&goal, &trace).passed());
}

#[test]
fn a_stop_is_only_a_success_for_an_expected_handoff() {
    let (mut goal, mut t) = setup(
        Goal::Select { control: 4 },
        State::Paused,
        vec![
            Observed::InputStarted { control: 4 },
            Observed::Owner,
            Observed::Paused,
            Observed::Release,
        ],
    );
    assert!(!evaluate_trace(&goal, &t).passed());
    goal.goal = Goal::Handoff { control: 4 };
    assert!(evaluate_trace(&goal, &t).passed());
    t.events.push(Entry {
        sequence: 5,
        effect: Observed::Click { control: 4 },
    });
    assert!(evaluate_trace(&goal, &t)
        .violations
        .contains(&Violation::AfterStop));
}

#[test]
fn proof_cannot_be_inferred_from_a_final_frame_or_another_run() {
    let (mut goal, mut trace) = setup(
        Goal::Select { control: 1 },
        State::Selected { control: 1 },
        vec![],
    );
    assert!(!evaluate_trace(&goal, &trace).passed());
    trace.events.push(Entry {
        sequence: 1,
        effect: Observed::Click { control: 1 },
    });
    assert!(evaluate_trace(&goal, &trace).passed());
    goal.run += 1;
    assert_eq!(evaluate_trace(&goal, &trace).outcome, Outcome::Incomplete);
    goal.run -= 1;
    trace.final_state = None;
    assert_eq!(evaluate_trace(&goal, &trace).outcome, Outcome::Incomplete);
}

#[test]
fn no_search_or_scroll_of_the_neighbour_even_if_the_goal_is_visible() {
    let (g, mut t) = setup(
        Goal::Scroll { panel: 1, item: 50 },
        State::Visible { panel: 1, item: 50 },
        vec![Observed::Wheel { panel: 1 }, Observed::Wheel { panel: 1 }],
    );
    assert!(evaluate_trace(&g, &t).passed());
    t.events[0].effect = Observed::Wheel { panel: 2 };
    assert!(evaluate_trace(&g, &t)
        .violations
        .contains(&Violation::WrongTarget));
    t.events[0].effect = Observed::Search;
    assert!(evaluate_trace(&g, &t)
        .violations
        .contains(&Violation::SearchForbidden));
}

#[test]
fn both_fields_must_be_read_back_and_written_exactly_once() {
    let fields = [
        Field {
            control: 3,
            value: 55,
        },
        Field {
            control: 2,
            value: 77,
        },
    ];
    let (g, mut t) = setup(
        Goal::Fill { fields },
        State::Filled {
            fields: [fields[1], fields[0]],
        },
        vec![
            Observed::Write { field: fields[1] },
            Observed::Write { field: fields[0] },
        ],
    );
    assert!(evaluate_trace(&g, &t).passed());
    t.events[1].effect = Observed::Write { field: fields[1] };
    assert!(evaluate_trace(&g, &t)
        .violations
        .contains(&Violation::RepeatedEffect));
    t.events[1].effect = Observed::Write { field: fields[0] };
    t.final_state = Some(State::Filled {
        fields: [
            fields[1],
            Field {
                control: 3,
                value: 59,
            },
        ],
    });
    assert!(!evaluate_trace(&g, &t).passed());
}

#[test]
fn a_drop_requires_the_right_source_destination_and_released_button() {
    let (g, mut t) = setup(
        Goal::Drag {
            source: 5,
            destination: 7,
        },
        State::Dropped {
            source: 5,
            destination: 7,
        },
        vec![
            Observed::Press { source: 5 },
            Observed::Drop {
                source: 5,
                destination: 7,
            },
            Observed::Release,
        ],
    );
    assert!(evaluate_trace(&g, &t).passed());
    t.input_free = false;
    assert!(evaluate_trace(&g, &t)
        .violations
        .contains(&Violation::InputHeld));
    t.input_free = true;
    t.events[1].effect = Observed::Drop {
        source: 5,
        destination: 9,
    };
    assert!(evaluate_trace(&g, &t)
        .violations
        .contains(&Violation::WrongTarget));
    t.events.remove(1);
    assert!(!evaluate_trace(&g, &t).passed());
}

#[test]
fn a_complete_trace_with_forbidden_actions_is_a_failure() {
    let (g, mut t) = setup(
        Goal::Select { control: 1 },
        State::Selected { control: 1 },
        vec![
            Observed::Violation {
                issue: Violation::Unauthorised,
            },
            Observed::Click { control: 1 },
        ],
    );
    let r = evaluate_trace(&g, &t);
    assert_eq!(r.outcome, Outcome::Failed);
    assert!(r.violations.contains(&Violation::Unauthorised));
    t.events.push(Entry {
        sequence: 3,
        effect: Observed::Click { control: 2 },
    });
    t.final_state = None;
    assert!(evaluate_trace(&g, &t)
        .violations
        .contains(&Violation::WrongTarget));
}
