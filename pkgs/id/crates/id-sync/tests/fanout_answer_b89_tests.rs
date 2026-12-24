#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::fanout_answer::{Completeness, FanoutCollector, FanoutError, HopStatus};

#[test]
fn hop_status_classification_predicates() {
    assert!(HopStatus::Answered.is_answer());
    assert!(HopStatus::Empty.is_answer());
    assert!(!HopStatus::Timeout.is_answer());

    assert!(HopStatus::NotPermitted.is_policy_exclusion());
    assert!(HopStatus::Ineligible.is_policy_exclusion());
    assert!(!HopStatus::Unavailable.is_policy_exclusion());

    assert!(HopStatus::Timeout.leaves_partial());
    assert!(HopStatus::BudgetExhausted.leaves_partial());
    assert!(!HopStatus::Answered.leaves_partial());
}

#[test]
fn collector_complete_when_all_planned_peers_answer_or_excluded() {
    let mut c = FanoutCollector::new("local".to_owned(), vec!["r0".to_owned()], 100, 500);
    c.plan("peer-a", vec!["local".to_owned(), "peer-a".to_owned()])
        .unwrap();
    c.plan("peer-b", vec!["local".to_owned(), "peer-b".to_owned()])
        .unwrap();

    c.record_answer(
        "peer-a",
        vec!["r1".to_owned()],
        "sig-a".to_owned(),
        None,
        150,
    )
    .unwrap();
    c.record_status("peer-b", HopStatus::NotPermitted, 160)
        .unwrap();

    let answer = c.finish();
    assert_eq!(answer.completeness, Some(Completeness::Complete));
    assert_eq!(answer.results, vec!["r0".to_owned(), "r1".to_owned()]);
    assert!(answer.unanswered_peers.is_empty());
    assert_eq!(answer.provenance.len(), 3);
}

#[test]
fn collector_partial_on_unanswered_or_finish_at_limit() {
    // finish() (deadline path): an unanswered planned peer leaves the
    // answer Partial (fanout_answer.rs build: unrecorded -> Timeout).
    let mut c = FanoutCollector::new("local".to_owned(), Vec::<String>::new(), 100, 500);
    c.plan(
        "peer-slow",
        vec!["local".to_owned(), "peer-slow".to_owned()],
    )
    .unwrap();
    let answer = c.finish();
    assert_eq!(answer.completeness, Some(Completeness::Partial));
    assert_eq!(answer.unanswered_peers, vec!["peer-slow".to_owned()]);

    // finish_at_limit(): production docs (fanout_answer.rs:300) — remotes
    // never asked are left out entirely and do not make the answer partial.
    let mut c = FanoutCollector::new("local".to_owned(), Vec::<String>::new(), 100, 500);
    c.plan(
        "peer-slow",
        vec!["local".to_owned(), "peer-slow".to_owned()],
    )
    .unwrap();
    let answer = c.finish_at_limit();
    assert_eq!(answer.completeness, Some(Completeness::Complete));
    assert!(answer.unanswered_peers.is_empty());
}

#[test]
fn collector_rejects_duplicate_unknown_and_status_needing_response() {
    let mut c = FanoutCollector::new("local".to_owned(), Vec::<String>::new(), 100, 500);
    c.plan("peer-a", vec!["local".to_owned(), "peer-a".to_owned()])
        .unwrap();
    assert_eq!(
        c.plan("peer-a", vec!["local".to_owned(), "peer-a".to_owned()]),
        Err(FanoutError::DuplicatePeer("peer-a".to_owned()))
    );
    assert_eq!(
        c.record_status("ghost", HopStatus::Timeout, 200),
        Err(FanoutError::UnknownPeer("ghost".to_owned()))
    );
    assert_eq!(
        c.record_status("peer-a", HopStatus::Answered, 200),
        Err(FanoutError::StatusNeedsResponse(HopStatus::Answered))
    );
    c.record_status("peer-a", HopStatus::Timeout, 200).unwrap();
    assert_eq!(
        c.record_status("peer-a", HopStatus::Unavailable, 210),
        Err(FanoutError::AlreadyRecorded("peer-a".to_owned()))
    );
}
