use super::*;
use mika_core::work_order::TaskId;

fn owner() -> Stamp {
    Stamp {
        task_id: TaskId(42),
        epoch: 6,
    }
}
fn source() -> Source {
    Source {
        name: "fix/esc".into(),
        change: Revision {
            parent: "11".repeat(20),
            tree: "dd".repeat(20),
            commits: vec!["a1".repeat(20)],
            version: "ab".repeat(32),
            files: vec!["src/escape.rs".into()],
        },
    }
}
fn push(recipient: Recipient) -> Intent {
    Intent::Push {
        recipient,
        branch: "review/esc".into(),
        lose_reply: true,
    }
}
fn request(recipient: Recipient) -> Intent {
    Intent::PullRequest {
        recipient,
        branch: "review/esc".into(),
        target: "main".into(),
        title: "Boundary behaviour".into(),
        body: "Fix equality at 600 ms.".into(),
        lose_reply: true,
    }
}
#[test]
fn the_recipient_reconciles_uncertain_results_without_a_second_send() {
    let mut lab = Lab::default();
    let stop = CancellationToken::new();
    let current = source();
    let action = push(Recipient::First);
    let changed = push(Recipient::Second);
    let pr = request(Recipient::First);
    let key = lab
        .prepare(owner(), &stop, &current, action.clone())
        .unwrap()
        .ticket;
    assert!(lab.decide(owner(), &current, &key, changed, true).is_err());
    assert_eq!(lab.counts(), (0, 0));
    let key = lab
        .prepare(owner(), &stop, &current, action.clone())
        .unwrap()
        .ticket;
    let mut newer = current.clone();
    newer.change.commits[0] = "cc".repeat(20);
    assert!(lab
        .decide(owner(), &newer, &key, action.clone(), true)
        .is_err());
    assert_eq!(lab.counts(), (0, 0));
    let key = lab
        .prepare(owner(), &stop, &current, action.clone())
        .unwrap()
        .ticket;
    assert_eq!(
        lab.decide(owner(), &current, &key, action.clone(), false)
            .unwrap()
            .state,
        State::Declined
    );
    assert_eq!(lab.counts(), (0, 0));
    assert!(lab.prepare(owner(), &stop, &current, pr.clone()).is_err());
    let confirmed = lab
        .prepare(owner(), &stop, &current, action.clone())
        .unwrap();
    let result = lab
        .decide(owner(), &current, &confirmed.ticket, action.clone(), true)
        .unwrap();
    assert_eq!(result.state, State::Unknown);
    assert_eq!(lab.counts(), (1, 0));
    assert!(lab
        .prepare(owner(), &stop, &current, action.clone())
        .is_err());
    assert!(lab.prepare(owner(), &stop, &current, pr.clone()).is_err());
    assert!(lab
        .decide(owner(), &current, &confirmed.ticket, action.clone(), true)
        .is_err());
    assert_eq!(lab.reconcile().unwrap().state, State::Accepted);
    assert!(lab.prepare(owner(), &stop, &current, action).is_err());
    assert!(!lab
        .receiver
        .has_push(Recipient::Second, "review/esc", &current.change));
    let approval = lab.prepare(owner(), &stop, &current, pr.clone()).unwrap();
    assert!(lab
        .decide(owner(), &current, &confirmed.ticket, pr.clone(), true)
        .is_err());
    assert_eq!(lab.counts(), (1, 0));
    let key = lab
        .prepare(owner(), &stop, &current, pr.clone())
        .unwrap()
        .ticket;
    assert_eq!(
        lab.decide(owner(), &current, &key, pr.clone(), false)
            .unwrap()
            .state,
        State::Declined
    );
    let mut other = pr.clone();
    if let Intent::PullRequest { body, .. } = &mut other {
        body.push('!');
    }
    let key = lab
        .prepare(owner(), &stop, &current, pr.clone())
        .unwrap()
        .ticket;
    assert!(lab.decide(owner(), &current, &key, other, true).is_err());
    assert_eq!(lab.counts(), (1, 0));
    let key = lab
        .prepare(owner(), &stop, &current, pr.clone())
        .unwrap()
        .ticket;
    assert_ne!(approval.ticket, key);
    assert_eq!(
        lab.decide(owner(), &current, &key, pr.clone(), true)
            .unwrap()
            .state,
        State::Unknown
    );
    assert!(lab.prepare(owner(), &stop, &current, pr.clone()).is_err());
    assert_eq!(lab.reconcile().unwrap().state, State::Accepted);
    assert!(lab.prepare(owner(), &stop, &current, pr.clone()).is_err());
    assert!(lab.decide(owner(), &current, &key, pr, true).is_err());
    assert_eq!(lab.counts(), (1, 1));
}

#[test]
fn a_revoked_or_changed_request_never_reaches_another_recipient() {
    let mut lab = Lab::default();
    let stop = CancellationToken::new();
    let action = push(Recipient::First);
    let key = lab
        .prepare(owner(), &stop, &source(), action.clone())
        .unwrap()
        .ticket;
    stop.cancel();
    assert!(lab
        .decide(owner(), &source(), &key, action.clone(), true)
        .is_err());
    assert_eq!(lab.counts(), (0, 0));
    for value in [
        serde_json::json!({"kind":"push","recipient":"https://example.com","branch":"review","lose_reply":false}),
        serde_json::json!({"kind":"push","recipient":"first","branch":"review","lose_reply":false,"remote":"anything"}),
        serde_json::json!({"kind":"pull_request","recipient":"first","branch":"review","target":"main","title":"x","body":"text","merge":true,"lose_reply":false}),
    ] {
        assert!(serde_json::from_value::<Intent>(value).is_err());
    }
    let fresh = CancellationToken::new();
    let normal = Intent::Push {
        recipient: Recipient::Second,
        branch: "review/esc".into(),
        lose_reply: false,
    };
    let offer = lab
        .prepare(owner(), &fresh, &source(), normal.clone())
        .unwrap();
    assert_eq!(
        lab.decide(owner(), &source(), &offer.ticket, normal, true)
            .unwrap()
            .state,
        State::Accepted
    );
    assert_eq!(lab.counts(), (1, 0));
}
