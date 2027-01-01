//! Defensive offline-replay adversarial tests for `id_sync::fanout_answer` (#11414).
//!
//! Covers deadline-boundary clamping and replay locking, error-path slot
//! preservation, `finish_at_limit` partial-completeness retention with
//! contiguous hop renumbering, zero-deadline and empty-local boundaries, and
//! fail-closed JSON deserialization of `FanoutAnswer` and `ProvenanceEntry`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::fanout_answer::{
    Completeness, FanoutAnswer, FanoutCollector, FanoutError, HopStatus, ProvenanceEntry,
};

#[test]
fn offline_replay_record_answer_at_and_above_deadline_drops_results_sig_and_receipt_and_prevents_retry()
 {
    const DEADLINE: u64 = 5_000;
    let mut collector: FanoutCollector<String> =
        FanoutCollector::new("local".to_owned(), vec!["l0".to_owned()], 100, DEADLINE);
    collector
        .plan("peer-at", vec!["local".to_owned(), "peer-at".to_owned()])
        .unwrap();
    collector
        .plan(
            "peer-max",
            vec![
                "local".to_owned(),
                "relay".to_owned(),
                "peer-max".to_owned(),
            ],
        )
        .unwrap();

    // Responses arriving at exact deadline or at u64::MAX must be converted to
    // Timeout with empty results, stripped signature/receipt, and clamped time.
    collector
        .record_answer(
            "peer-at",
            vec!["late-eq".to_owned()],
            "sig-eq".to_owned(),
            Some("rcpt-eq".to_owned()),
            DEADLINE,
        )
        .unwrap();
    collector
        .record_answer(
            "peer-max",
            vec!["late-max".to_owned()],
            "sig-max".to_owned(),
            Some("rcpt-max".to_owned()),
            u64::MAX,
        )
        .unwrap();

    assert_eq!(collector.planned_count(), 2);
    assert_eq!(collector.recorded_count(), 2);
    assert_eq!(collector.pending_count(), 0);

    // A timed-out slot is permanently sealed: replaying with a forged earlier
    // timestamp or overwriting with a policy exclusion must fail closed.
    assert_eq!(
        collector.record_answer(
            "peer-at",
            vec!["forged".to_owned()],
            "sig-forged".to_owned(),
            None,
            101,
        ),
        Err(FanoutError::AlreadyRecorded("peer-at".to_owned()))
    );
    assert_eq!(
        collector.record_status("peer-max", HopStatus::Ineligible, 102),
        Err(FanoutError::AlreadyRecorded("peer-max".to_owned()))
    );

    let answer = collector.finish();
    assert_eq!(answer.results, vec!["l0".to_owned()]);
    assert!(answer.is_partial());
    assert!(!answer.is_complete());
    assert!(!answer.is_local_only());
    assert_eq!(answer.completeness, Some(Completeness::Partial));
    assert_eq!(answer.unanswered_count(), 2);
    assert_eq!(
        answer.unanswered_peers,
        vec!["peer-at".to_owned(), "peer-max".to_owned()]
    );
    assert_eq!(answer.provenance.len(), 3);

    for (idx, expected_peer) in [(1, "peer-at"), (2, "peer-max")] {
        let entry = &answer.provenance[idx];
        assert_eq!(entry.peer_id, expected_peer);
        assert_eq!(entry.status, HopStatus::Timeout);
        assert_eq!(entry.responder_signature, None);
        assert_eq!(entry.receipt_digest, None);
        assert_eq!(entry.generated_at, DEADLINE);
    }
}

#[test]
fn offline_replay_record_status_rejects_empty_and_preserves_slot_on_error() {
    let mut collector: FanoutCollector<String> =
        FanoutCollector::new("local".to_owned(), Vec::new(), 10, 1_000);
    collector
        .plan("peer-a", vec!["local".to_owned(), "peer-a".to_owned()])
        .unwrap();

    assert_eq!(
        collector.record_status("peer-a", HopStatus::Empty, 20),
        Err(FanoutError::StatusNeedsResponse(HopStatus::Empty))
    );
    assert_eq!(
        collector.record_status("peer-a", HopStatus::Answered, 20),
        Err(FanoutError::StatusNeedsResponse(HopStatus::Answered))
    );
    assert_eq!(
        collector.record_answer(
            "peer-unknown",
            vec!["x".to_owned()],
            "sig".to_owned(),
            None,
            20,
        ),
        Err(FanoutError::UnknownPeer("peer-unknown".to_owned()))
    );

    // Rejected calls must not consume the planned slot.
    assert_eq!(collector.recorded_count(), 0);
    assert_eq!(collector.pending_count(), 1);

    collector
        .record_answer(
            "peer-a",
            Vec::new(),
            "sig-empty".to_owned(),
            Some("rcpt-1".to_owned()),
            25,
        )
        .unwrap();
    assert_eq!(collector.recorded_count(), 1);
    assert_eq!(collector.pending_count(), 0);

    let answer = collector.finish();
    assert!(answer.is_complete());
    assert_eq!(answer.unanswered_count(), 0);
    assert!(answer.results.is_empty());
    assert_eq!(answer.provenance.len(), 2);
    assert_eq!(answer.provenance[1].status, HopStatus::Empty);
    assert_eq!(
        answer.provenance[1].responder_signature.as_deref(),
        Some("sig-empty")
    );
    assert_eq!(
        answer.provenance[1].receipt_digest.as_deref(),
        Some("rcpt-1")
    );
    assert_eq!(answer.provenance[1].generated_at, 25);
}

#[test]
fn offline_replay_finish_at_limit_retains_recorded_absences_and_renumbers_hops_contiguously() {
    const DEADLINE: u64 = 2_000;
    let mut collector: FanoutCollector<String> =
        FanoutCollector::new("local".to_owned(), vec!["l0".to_owned()], 10, DEADLINE);
    collector
        .plan("peer-1", vec!["local".to_owned(), "peer-1".to_owned()])
        .unwrap();
    collector
        .plan("peer-2", vec!["local".to_owned(), "peer-2".to_owned()])
        .unwrap();
    collector
        .plan("peer-3", vec!["local".to_owned(), "peer-3".to_owned()])
        .unwrap();
    collector
        .plan("peer-4", vec!["local".to_owned(), "peer-4".to_owned()])
        .unwrap();

    // peer-1 times out via late answer, peer-2 answers, peer-3 is policy-excluded,
    // and peer-4 is never asked before the limit is met.
    collector
        .record_answer(
            "peer-1",
            vec!["dropped".to_owned()],
            "sig-1".to_owned(),
            None,
            DEADLINE + 1,
        )
        .unwrap();
    collector
        .record_answer(
            "peer-2",
            vec!["r2".to_owned()],
            "sig-2".to_owned(),
            None,
            50,
        )
        .unwrap();
    collector
        .record_status("peer-3", HopStatus::Ineligible, 60)
        .unwrap();

    let answer = collector.finish_at_limit();
    assert!(answer.is_partial());
    assert_eq!(answer.results, vec!["l0".to_owned(), "r2".to_owned()]);
    assert_eq!(answer.unanswered_peers, vec!["peer-1".to_owned()]);
    assert_eq!(answer.provenance.len(), 4);
    assert_eq!(
        answer
            .provenance
            .iter()
            .map(|entry| (entry.hop_index, entry.peer_id.as_str(), entry.status))
            .collect::<Vec<_>>(),
        vec![
            (0, "local", HopStatus::Answered),
            (1, "peer-1", HopStatus::Timeout),
            (2, "peer-2", HopStatus::Answered),
            (3, "peer-3", HopStatus::Ineligible),
        ]
    );

    // When an earlier planned peer is skipped as unrecorded under finish_at_limit,
    // subsequent recorded peers must still receive contiguous hop indices.
    let mut skipped_first: FanoutCollector<String> =
        FanoutCollector::new("local".to_owned(), Vec::new(), 10, DEADLINE);
    skipped_first
        .plan(
            "peer-skipped",
            vec!["local".to_owned(), "peer-skipped".to_owned()],
        )
        .unwrap();
    skipped_first
        .plan("peer-hit", vec!["local".to_owned(), "peer-hit".to_owned()])
        .unwrap();
    skipped_first
        .record_answer(
            "peer-hit",
            vec!["ok".to_owned()],
            "sig-hit".to_owned(),
            None,
            40,
        )
        .unwrap();

    let compacted = skipped_first.finish_at_limit();
    assert!(compacted.is_complete());
    assert!(compacted.unanswered_peers.is_empty());
    assert_eq!(compacted.provenance.len(), 2);
    assert_eq!(compacted.provenance[0].hop_index, 0);
    assert_eq!(compacted.provenance[1].hop_index, 1);
    assert_eq!(compacted.provenance[1].peer_id, "peer-hit");
}

#[test]
fn offline_replay_zero_deadline_and_empty_local_store_boundaries() {
    let mut zero_deadline: FanoutCollector<String> =
        FanoutCollector::new("local".to_owned(), Vec::new(), 0, 0);
    assert_eq!(zero_deadline.deadline(), 0);
    zero_deadline
        .plan(
            "peer-zero",
            vec!["local".to_owned(), "peer-zero".to_owned()],
        )
        .unwrap();
    zero_deadline
        .record_answer(
            "peer-zero",
            vec!["hit".to_owned()],
            "sig-zero".to_owned(),
            None,
            0,
        )
        .unwrap();

    let timed_out = zero_deadline.finish();
    assert!(timed_out.is_partial());
    assert!(timed_out.results.is_empty());
    assert_eq!(timed_out.unanswered_peers, vec!["peer-zero".to_owned()]);
    assert_eq!(timed_out.provenance[0].status, HopStatus::Empty);
    assert_eq!(timed_out.provenance[0].responder_signature, None);
    assert_eq!(timed_out.provenance[1].status, HopStatus::Timeout);
    assert_eq!(timed_out.provenance[1].generated_at, 0);

    // Empty local store with only policy-excluded remotes still yields Complete.
    let mut policy_only: FanoutCollector<String> =
        FanoutCollector::new("local".to_owned(), Vec::new(), 10, 500);
    policy_only
        .plan(
            "peer-inelig",
            vec!["local".to_owned(), "peer-inelig".to_owned()],
        )
        .unwrap();
    policy_only
        .plan(
            "peer-denied",
            vec!["local".to_owned(), "peer-denied".to_owned()],
        )
        .unwrap();
    policy_only
        .record_status("peer-inelig", HopStatus::Ineligible, 15)
        .unwrap();
    policy_only
        .record_status("peer-denied", HopStatus::NotPermitted, 16)
        .unwrap();

    let complete = policy_only.finish();
    assert!(complete.is_complete());
    assert!(!complete.is_partial());
    assert!(!complete.is_local_only());
    assert_eq!(complete.unanswered_count(), 0);
    assert_eq!(complete.provenance[0].status, HopStatus::Empty);
    assert_eq!(complete.provenance[1].status, HopStatus::Ineligible);
    assert_eq!(complete.provenance[2].status, HopStatus::NotPermitted);
}

#[test]
fn offline_replay_json_roundtrip_and_type_confusion_fail_closed() {
    // v1 local-only empty answer must omit fan-out keys and round-trip cleanly.
    let local_only: FanoutAnswer<String> =
        FanoutCollector::new("local".to_owned(), Vec::new(), 50, 500).finish();
    assert!(local_only.is_local_only());
    assert!(!local_only.is_complete());
    assert!(!local_only.is_partial());

    let local_json = serde_json::to_string(&local_only).unwrap();
    let local_val: serde_json::Value = serde_json::from_str(&local_json).unwrap();
    let obj = local_val.as_object().unwrap();
    assert_eq!(obj.len(), 1);
    assert!(obj.contains_key("results"));
    let decoded_local: FanoutAnswer<String> = serde_json::from_str(&local_json).unwrap();
    assert_eq!(decoded_local, local_only);

    // Multi-hop answer with signature and receipt round-trips losslessly.
    let mut collector: FanoutCollector<String> =
        FanoutCollector::new("local".to_owned(), vec!["a".to_owned()], 10, 1_000);
    collector
        .plan(
            "peer-1",
            vec!["local".to_owned(), "relay".to_owned(), "peer-1".to_owned()],
        )
        .unwrap();
    collector
        .record_answer(
            "peer-1",
            vec!["b".to_owned()],
            "sig-1".to_owned(),
            Some("rcpt-1".to_owned()),
            100,
        )
        .unwrap();
    let multi = collector.finish();
    let multi_json = serde_json::to_string(&multi).unwrap();
    let decoded_multi: FanoutAnswer<String> = serde_json::from_str(&multi_json).unwrap();
    assert_eq!(decoded_multi, multi);

    // Unknown fields, unknown enum variants, and type-confused timestamps must fail closed.
    let invalid_answers = [
        r#"{"results":[],"extra":true}"#,
        r#"{"results":[],"completeness":"global"}"#,
        r#"{"results":[],"provenance":[{"hop_index":0,"peer_id":"p","path":[],"status":"unknown_status","generated_at":1}]}"#,
        r#"{"results":[],"provenance":[{"hop_index":0,"peer_id":"p","path":[],"status":"answered","generated_at":1,"injected":42}]}"#,
        r#"{"results":[],"provenance":[{"hop_index":0,"peer_id":"p","path":[],"status":"answered","generated_at":"100"}]}"#,
        r#"{"results":[],"provenance":[{"hop_index":0,"peer_id":"p","path":[],"status":"answered","generated_at":-1}]}"#,
    ];
    for payload in invalid_answers {
        assert!(
            serde_json::from_str::<FanoutAnswer<String>>(payload).is_err(),
            "expected invalid FanoutAnswer payload to fail closed: {payload}"
        );
    }

    let invalid_entry =
        r#"{"hop_index":0,"peer_id":"p","path":[],"status":"timeout","generated_at":10,"bogus":1}"#;
    assert!(serde_json::from_str::<ProvenanceEntry>(invalid_entry).is_err());
}
