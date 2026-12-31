//! Integration tests for `id_sync::fanout_answer` (Refs #11414).

use id_sync::fanout_answer::{Completeness, FanoutCollector, FanoutError, HopStatus};

#[test]
fn local_only_fanout_omits_envelope_fields_for_v1_compatibility() {
    let collector = FanoutCollector::new("local".to_owned(), vec!["r1".to_owned()], 100, 500);
    assert_eq!(collector.deadline(), 500);
    assert_eq!(collector.planned_count(), 0);
    assert_eq!(collector.recorded_count(), 0);
    assert_eq!(collector.pending_count(), 0);

    let answer = collector.finish();
    assert!(answer.is_local_only());
    assert!(!answer.is_complete());
    assert!(!answer.is_partial());
    assert_eq!(answer.unanswered_count(), 0);
    assert_eq!(answer.results, vec!["r1".to_owned()]);
    assert!(answer.provenance.is_empty());

    let serialized = serde_json::to_value(&answer);
    assert!(serialized.is_ok());
    if let Ok(val) = serialized {
        assert!(val.get("completeness").is_none());
        assert!(val.get("provenance").is_none());
        assert!(val.get("unanswered_peers").is_none());
    }
}

#[test]
fn policy_exclusions_keep_completeness_complete_while_recording_provenance() {
    let mut collector = FanoutCollector::new("local".to_owned(), vec![1_u32], 100, 500);
    assert_eq!(
        collector.plan("peer-a", vec!["local".to_owned(), "peer-a".to_owned()]),
        Ok(())
    );
    assert_eq!(
        collector.plan("peer-b", vec!["local".to_owned(), "peer-b".to_owned()]),
        Ok(())
    );
    assert_eq!(
        collector.plan(
            "peer-c",
            vec!["local".to_owned(), "relay".to_owned(), "peer-c".to_owned()]
        ),
        Ok(())
    );
    assert_eq!(collector.planned_count(), 3);
    assert_eq!(collector.pending_count(), 3);

    assert_eq!(
        collector.record_answer("peer-a", vec![2, 3], "sig-a".to_owned(), None, 250),
        Ok(())
    );
    assert_eq!(
        collector.record_status("peer-b", HopStatus::Ineligible, 120),
        Ok(())
    );
    assert_eq!(
        collector.record_status("peer-c", HopStatus::NotPermitted, 130),
        Ok(())
    );
    assert_eq!(collector.recorded_count(), 3);
    assert_eq!(collector.pending_count(), 0);

    let answer = collector.finish();
    assert!(answer.is_complete());
    assert!(!answer.is_partial());
    assert_eq!(answer.completeness, Some(Completeness::Complete));
    assert_eq!(answer.unanswered_count(), 0);
    assert_eq!(answer.results, vec![1, 2, 3]);
    assert_eq!(answer.provenance.len(), 4);
    assert_eq!(answer.provenance[0].status, HopStatus::Answered);
    assert_eq!(answer.provenance[1].status, HopStatus::Answered);
    assert_eq!(answer.provenance[2].status, HopStatus::Ineligible);
    assert_eq!(answer.provenance[3].status, HopStatus::NotPermitted);
}

#[test]
fn deadline_cutoff_and_finish_at_limit_semantics() {
    let mut late = FanoutCollector::new("local".to_owned(), Vec::<u32>::new(), 100, 500);
    assert_eq!(late.plan("p-late", vec!["p-late".to_owned()]), Ok(()));
    assert_eq!(late.plan("p-silent", vec!["p-silent".to_owned()]), Ok(()));

    // Arriving exactly at deadline counts as Timeout and drops results/signature.
    assert_eq!(
        late.record_answer("p-late", vec![99], "sig-late".to_owned(), None, 500),
        Ok(())
    );
    let partial = late.finish();
    assert!(partial.is_partial());
    assert!(partial.results.is_empty());
    assert_eq!(
        partial.unanswered_peers,
        vec!["p-late".to_owned(), "p-silent".to_owned()]
    );
    assert_eq!(partial.provenance[1].status, HopStatus::Timeout);
    assert_eq!(partial.provenance[1].responder_signature, None);
    assert_eq!(partial.provenance[2].status, HopStatus::Timeout);
    assert_eq!(partial.provenance[2].generated_at, 500);

    // finish_at_limit omits unasked remotes so answer stays Complete.
    let mut limited = FanoutCollector::new("local".to_owned(), vec![10_u32], 100, 500);
    assert_eq!(limited.plan("p1", vec!["p1".to_owned()]), Ok(()));
    assert_eq!(limited.plan("p2", vec!["p2".to_owned()]), Ok(()));
    assert_eq!(
        limited.record_answer(
            "p1",
            vec![20],
            "sig-1".to_owned(),
            Some("rcpt-1".to_owned()),
            200
        ),
        Ok(())
    );
    let complete = limited.finish_at_limit();
    assert!(complete.is_complete());
    assert_eq!(complete.results, vec![10, 20]);
    assert_eq!(complete.provenance.len(), 2);
    assert_eq!(
        complete.provenance[1].receipt_digest.as_deref(),
        Some("rcpt-1")
    );
}

#[test]
fn collector_rejects_duplicate_unknown_already_recorded_and_answer_status_errors() {
    let mut collector = FanoutCollector::new("local".to_owned(), Vec::<u32>::new(), 100, 500);
    assert_eq!(collector.plan("p1", vec!["p1".to_owned()]), Ok(()));
    assert_eq!(
        collector.plan("p1", vec!["p1".to_owned()]),
        Err(FanoutError::DuplicatePeer("p1".to_owned()))
    );
    assert_eq!(
        collector.record_status("ghost", HopStatus::Unavailable, 150),
        Err(FanoutError::UnknownPeer("ghost".to_owned()))
    );
    assert_eq!(
        collector.record_status("p1", HopStatus::Answered, 150),
        Err(FanoutError::StatusNeedsResponse(HopStatus::Answered))
    );
    assert_eq!(
        collector.record_status("p1", HopStatus::Empty, 150),
        Err(FanoutError::StatusNeedsResponse(HopStatus::Empty))
    );
    assert_eq!(
        collector.record_answer("p1", Vec::new(), "sig-empty".to_owned(), None, 200),
        Ok(())
    );
    assert_eq!(
        collector.record_status("p1", HopStatus::Refused, 250),
        Err(FanoutError::AlreadyRecorded("p1".to_owned()))
    );
}
