#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::session_checkpoint::{
    CHECKPOINT_KIND, CheckpointError, CheckpointPolicy, DEFAULT_CHECKPOINT_EVENT_LIMIT,
    DEFAULT_CHECKPOINT_INTERVAL_MS, MAX_PARTICIPANTS, MAX_PURPOSE_BYTES, MacScope,
    SegmentCheckpoint, SessionCheckpoint, SessionHeader, check_session_checkpoint,
    is_checkpoint_kind,
};
use p2panda_core::Hash;

#[test]
fn checkpoint_constants_and_default_policy() {
    assert_eq!(CHECKPOINT_KIND, "session.checkpoint");
    assert_eq!(MAX_PURPOSE_BYTES, 256);
    assert_eq!(MAX_PARTICIPANTS, 64);
    assert!(is_checkpoint_kind(CHECKPOINT_KIND));
    assert!(!is_checkpoint_kind("session.other"));

    let policy = CheckpointPolicy::default();
    assert_eq!(policy.event_limit, DEFAULT_CHECKPOINT_EVENT_LIMIT);
    assert_eq!(policy.interval_ms, DEFAULT_CHECKPOINT_INTERVAL_MS);
}

#[test]
fn check_session_checkpoint_rejects_wrong_kind_and_empty_purpose() {
    let cp = SessionCheckpoint {
        header: SessionHeader {
            session_id: Hash::digest(b"sess"),
            purpose: String::new(),
            participants: Vec::new(),
            started_ms: 100,
            nonce: Hash::digest(b"nonce"),
            mac_key_commitment: Hash::digest(b"mac"),
            mac_scope: MacScope::Shared,
        },
        segment: SegmentCheckpoint {
            segment_seq: 0,
            prev_checkpoint: None,
            root: Hash::digest(b"root"),
            event_count: 1,
            start_ms: 100,
            end_ms: 200,
            audit_blob: None,
        },
    };

    assert!(matches!(
        check_session_checkpoint("wrong.kind", &cp),
        Err(CheckpointError::KindMismatch { .. })
    ));
    assert!(matches!(
        check_session_checkpoint(CHECKPOINT_KIND, &cp),
        Err(CheckpointError::Field(_))
    ));
}
