//! Regression tests for `id_sync::fanout_answer` (`Refs #11414`).
//!
//! Covers `HopStatus` predicates, local-only v1 compatibility, planned-peer
//! ordering and error guards, deadline cutoffs, policy exclusions vs absences,
//! and `finish_at_limit` (`stop_at_limit`) provenance semantics.

use id_sync::fanout_answer::{Completeness, FanoutCollector, FanoutError, HopStatus};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn hop_status_predicates_partition_answers_policy_and_partial_absences() {
    let all_statuses = [
        (HopStatus::Answered, true, false, false),
        (HopStatus::Empty, true, false, false),
        (HopStatus::NotPermitted, false, true, false),
        (HopStatus::Ineligible, false, true, false),
        (HopStatus::Timeout, false, false, true),
        (HopStatus::Unavailable, false, false, true),
        (HopStatus::Refused, false, false, true),
        (HopStatus::BudgetExhausted, false, false, true),
        (HopStatus::ResultEvicted, false, false, true),
    ];

    for (status, is_answer, is_policy, leaves_partial) in all_statuses {
        assert_eq!(status.is_answer(), is_answer);
        assert_eq!(status.is_policy_exclusion(), is_policy);
        assert_eq!(status.leaves_partial(), leaves_partial);
        assert_eq!(
            usize::from(is_answer) + usize::from(is_policy) + usize::from(leaves_partial),
            1
        );
    }
}

#[test]
fn local_only_fanout_has_no_completeness_claim_or_remote_provenance() {
    let collector = FanoutCollector::new(
        "peer-local".to_owned(),
        vec!["local-1".to_owned(), "local-2".to_owned()],
        1_000,
        2_000,
    );
    assert_eq!(collector.deadline(), 2_000);
    assert_eq!(collector.planned_count(), 0);
    assert_eq!(collector.recorded_count(), 0);
    assert_eq!(collector.pending_count(), 0);

    let answer = collector.finish();
    assert!(answer.is_local_only());
    // Local-only answers carry no completeness claim (fanout_answer.rs:127-148).
    assert_eq!(answer.completeness, None);
    assert!(!answer.is_complete());
    assert!(!answer.is_partial());
    assert_eq!(answer.unanswered_count(), 0);
    assert_eq!(
        answer.results,
        vec!["local-1".to_owned(), "local-2".to_owned()]
    );
    assert!(answer.provenance.is_empty());
    assert!(answer.unanswered_peers.is_empty());
}

#[test]
fn answers_and_policy_exclusions_preserve_complete_claim() -> TestResult {
    let mut collector = FanoutCollector::new(
        "peer-origin".to_owned(),
        vec!["local-hit".to_owned()],
        100,
        500,
    );
    collector.plan(
        "peer-a",
        vec!["peer-origin".to_owned(), "peer-a".to_owned()],
    )?;
    collector.plan(
        "peer-b",
        vec!["peer-origin".to_owned(), "peer-b".to_owned()],
    )?;
    collector.plan(
        "peer-c",
        vec!["peer-origin".to_owned(), "peer-c".to_owned()],
    )?;
    collector.plan(
        "peer-d",
        vec!["peer-origin".to_owned(), "peer-d".to_owned()],
    )?;
    assert_eq!(collector.planned_count(), 4);
    assert_eq!(collector.pending_count(), 4);

    collector.record_answer(
        "peer-a",
        vec!["remote-a".to_owned()],
        "sig-a".to_owned(),
        Some("digest-a".to_owned()),
        200,
    )?;
    collector.record_answer("peer-b", Vec::new(), "sig-b".to_owned(), None, 250)?;
    collector.record_status("peer-c", HopStatus::Ineligible, 260)?;
    collector.record_status("peer-d", HopStatus::NotPermitted, 270)?;
    assert_eq!(collector.recorded_count(), 4);
    assert_eq!(collector.pending_count(), 0);

    let answer = collector.finish();
    assert!(!answer.is_local_only());
    assert_eq!(answer.completeness, Some(Completeness::Complete));
    assert!(answer.is_complete());
    assert!(!answer.is_partial());
    assert_eq!(answer.unanswered_count(), 0);
    assert_eq!(
        answer.results,
        vec!["local-hit".to_owned(), "remote-a".to_owned()]
    );
    assert_eq!(answer.provenance.len(), 5);
    assert_eq!(answer.provenance[0].peer_id, "peer-origin");
    assert_eq!(answer.provenance[0].status, HopStatus::Answered);
    assert_eq!(answer.provenance[1].peer_id, "peer-a");
    assert_eq!(answer.provenance[1].status, HopStatus::Answered);
    assert_eq!(
        answer.provenance[1].responder_signature.as_deref(),
        Some("sig-a")
    );
    assert_eq!(
        answer.provenance[1].receipt_digest.as_deref(),
        Some("digest-a")
    );
    assert_eq!(answer.provenance[2].status, HopStatus::Empty);
    assert_eq!(answer.provenance[3].status, HopStatus::Ineligible);
    assert_eq!(answer.provenance[4].status, HopStatus::NotPermitted);
    Ok(())
}

#[test]
fn late_answers_and_unrecorded_peers_mark_partial_with_timeout() -> TestResult {
    let mut collector = FanoutCollector::<String>::new("origin".to_owned(), Vec::new(), 10, 100);
    collector.plan(
        "peer-on-time",
        vec!["origin".to_owned(), "peer-on-time".to_owned()],
    )?;
    collector.plan(
        "peer-at-deadline",
        vec!["origin".to_owned(), "peer-at-deadline".to_owned()],
    )?;
    collector.plan(
        "peer-never-replied",
        vec!["origin".to_owned(), "peer-never-replied".to_owned()],
    )?;

    collector.record_answer(
        "peer-on-time",
        vec!["ok".to_owned()],
        "sig-ok".to_owned(),
        None,
        99,
    )?;
    // Arrival at `at >= deadline` must be discarded and recorded as Timeout at deadline.
    collector.record_answer(
        "peer-at-deadline",
        vec!["too-late".to_owned()],
        "sig-late".to_owned(),
        Some("late-digest".to_owned()),
        100,
    )?;

    let answer = collector.finish();
    assert_eq!(answer.completeness, Some(Completeness::Partial));
    assert!(answer.is_partial());
    assert_eq!(answer.results, vec!["ok".to_owned()]);
    assert_eq!(answer.unanswered_count(), 2);
    assert_eq!(
        answer.unanswered_peers,
        vec![
            "peer-at-deadline".to_owned(),
            "peer-never-replied".to_owned()
        ]
    );
    assert_eq!(answer.provenance[2].status, HopStatus::Timeout);
    assert_eq!(answer.provenance[2].generated_at, 100);
    assert!(answer.provenance[2].responder_signature.is_none());
    assert_eq!(answer.provenance[3].status, HopStatus::Timeout);
    assert_eq!(answer.provenance[3].generated_at, 100);
    Ok(())
}

#[test]
fn finish_at_limit_omits_unasked_peers_without_forcing_partial() -> TestResult {
    let mut collector = FanoutCollector::new("origin".to_owned(), Vec::new(), 10, 500);
    collector.plan("peer-1", vec!["origin".to_owned(), "peer-1".to_owned()])?;
    collector.plan("peer-2", vec!["origin".to_owned(), "peer-2".to_owned()])?;

    collector.record_answer(
        "peer-1",
        vec!["hit-1".to_owned()],
        "sig-1".to_owned(),
        None,
        50,
    )?;

    let answer = collector.finish_at_limit();
    assert!(answer.is_complete());
    assert_eq!(answer.unanswered_count(), 0);
    assert_eq!(answer.results, vec!["hit-1".to_owned()]);
    assert_eq!(answer.provenance.len(), 2);
    assert_eq!(answer.provenance[1].peer_id, "peer-1");
    Ok(())
}

#[test]
fn collector_error_guards_reject_duplicates_unknowns_and_answer_statuses() -> TestResult {
    let mut collector = FanoutCollector::<String>::new("origin".to_owned(), Vec::new(), 10, 500);
    collector.plan("peer-1", vec!["origin".to_owned(), "peer-1".to_owned()])?;

    assert_eq!(
        collector.plan("peer-1", vec!["origin".to_owned(), "peer-1".to_owned()]),
        Err(FanoutError::DuplicatePeer("peer-1".to_owned()))
    );
    assert_eq!(
        collector.record_status("peer-missing", HopStatus::Unavailable, 20),
        Err(FanoutError::UnknownPeer("peer-missing".to_owned()))
    );
    assert_eq!(
        collector.record_status("peer-1", HopStatus::Answered, 20),
        Err(FanoutError::StatusNeedsResponse(HopStatus::Answered))
    );
    assert_eq!(
        collector.record_status("peer-1", HopStatus::Empty, 20),
        Err(FanoutError::StatusNeedsResponse(HopStatus::Empty))
    );

    collector.record_status("peer-1", HopStatus::Refused, 25)?;
    assert_eq!(
        collector.record_status("peer-1", HopStatus::Unavailable, 30),
        Err(FanoutError::AlreadyRecorded("peer-1".to_owned()))
    );
    assert_eq!(
        collector.record_answer("peer-1", Vec::new(), "sig".to_owned(), None, 35),
        Err(FanoutError::AlreadyRecorded("peer-1".to_owned()))
    );
    Ok(())
}
