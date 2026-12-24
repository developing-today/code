#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_store::session_checkpoint::{
    CHECKPOINT_KIND, CheckpointError, CheckpointPolicy, DEFAULT_CHECKPOINT_EVENT_LIMIT,
    DEFAULT_CHECKPOINT_INTERVAL_MS, MacScope, SegmentCheckpoint, SessionCheckpoint, SessionHeader,
    check_session_checkpoint, is_checkpoint_kind,
};
use p2panda_core::Hash;

fn valid_checkpoint() -> SessionCheckpoint {
    let p1 = p2panda_core::SigningKey::from_bytes(&[121; 32]).verifying_key();
    let p2 = p2panda_core::SigningKey::from_bytes(&[122; 32]).verifying_key();
    SessionCheckpoint {
        header: SessionHeader {
            session_id: Hash::digest(b"sess-1"),
            purpose: "coop-world".to_owned(),
            participants: vec![p1, p2],
            started_ms: 1_000,
            nonce: Hash::digest(b"nonce-1"),
            mac_key_commitment: Hash::digest(b"mac-1"),
            mac_scope: MacScope::Shared,
        },
        segment: SegmentCheckpoint {
            segment_seq: 0,
            prev_checkpoint: None,
            root: Hash::digest(b"root-0"),
            event_count: 12,
            start_ms: 1_000,
            end_ms: 2_000,
            audit_blob: None,
        },
    }
}

#[test]
fn policy_defaults_and_kind_predicate() {
    let policy = CheckpointPolicy::default();
    assert_eq!(policy.event_limit, DEFAULT_CHECKPOINT_EVENT_LIMIT);
    assert_eq!(policy.interval_ms, DEFAULT_CHECKPOINT_INTERVAL_MS);
    assert!(is_checkpoint_kind(CHECKPOINT_KIND));
    assert!(!is_checkpoint_kind("note.create"));
}

#[test]
fn valid_checkpoint_passes_and_wrong_kind_fails() {
    let cp = valid_checkpoint();
    check_session_checkpoint(CHECKPOINT_KIND, &cp).unwrap();
    assert!(matches!(
        check_session_checkpoint("wrong.kind", &cp),
        Err(CheckpointError::KindMismatch { .. })
    ));
}

#[test]
fn invalid_time_range_and_empty_participants_fail_validation() {
    let mut bad_time = valid_checkpoint();
    bad_time.segment.end_ms = 500;
    assert!(matches!(
        check_session_checkpoint(CHECKPOINT_KIND, &bad_time),
        Err(CheckpointError::Field(_))
    ));

    let mut no_participants = valid_checkpoint();
    no_participants.header.participants.clear();
    assert!(matches!(
        check_session_checkpoint(CHECKPOINT_KIND, &no_participants),
        Err(CheckpointError::Field(_))
    ));
}
