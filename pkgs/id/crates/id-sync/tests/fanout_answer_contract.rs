#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::fanout_answer::{Completeness, FanoutCollector, FanoutError, HopStatus};

#[test]
fn hop_status_classification_helpers() {
    assert!(HopStatus::Answered.is_answer());
    assert!(HopStatus::Empty.is_answer());
    assert!(!HopStatus::Timeout.is_answer());

    assert!(HopStatus::Ineligible.is_policy_exclusion());
    assert!(HopStatus::NotPermitted.is_policy_exclusion());
    assert!(!HopStatus::Refused.is_policy_exclusion());

    assert!(HopStatus::Timeout.leaves_partial());
    assert!(HopStatus::Unavailable.leaves_partial());
    assert!(!HopStatus::Answered.leaves_partial());
    assert!(!HopStatus::NotPermitted.leaves_partial());
}

#[test]
fn fanout_collector_tracks_completeness_and_errors() {
    let mut collector = FanoutCollector::new("local".to_owned(), vec!["r0".to_owned()], 10, 100);
    collector.plan("peer-a", vec!["peer-a".to_owned()]).unwrap();
    assert_eq!(
        collector.plan("peer-a", vec!["peer-a".to_owned()]),
        Err(FanoutError::DuplicatePeer("peer-a".to_owned()))
    );
    assert_eq!(
        collector.record_status("missing", HopStatus::Timeout, 50),
        Err(FanoutError::UnknownPeer("missing".to_owned()))
    );

    collector
        .record_status("peer-a", HopStatus::Timeout, 90)
        .unwrap();
    let answer = collector.finish();
    assert_eq!(answer.results, vec!["r0".to_owned()]);
    assert_eq!(answer.completeness, Some(Completeness::Partial));
    assert_eq!(answer.unanswered_peers, vec!["peer-a".to_owned()]);
}
