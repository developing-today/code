//! Defensive offline-replay verification tests for signed session checkpoints
//! (`id_store::session_checkpoint`, Refs #3794).
//!
//! Covers event-kind mismatch rejection, purpose bounds and NFC normalization
//! enforcement, participant uniqueness and cardinality limits, segment-chain
//! predecessor invariants, monotonic clock-bound rejection, and checkpoint
//! policy due-threshold boundaries.

#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use id_store::session_checkpoint::{
    CHECKPOINT_KIND, CheckpointError, CheckpointPolicy, DEFAULT_CHECKPOINT_EVENT_LIMIT,
    DEFAULT_CHECKPOINT_INTERVAL_MS, MAX_PARTICIPANTS, MAX_PURPOSE_BYTES, MacScope,
    SegmentCheckpoint, SessionCheckpoint, SessionHeader, check_session_checkpoint,
    is_checkpoint_kind,
};
use p2panda_core::{Hash, SigningKey, VerifyingKey};

fn participant(seed: u8) -> VerifyingKey {
    SigningKey::from_bytes(&[seed; 32]).verifying_key()
}

fn valid_checkpoint() -> SessionCheckpoint {
    SessionCheckpoint {
        header: SessionHeader {
            session_id: Hash::digest(b"session-guard-1"),
            purpose: "offline replay guard".to_owned(),
            participants: vec![participant(1), participant(2)],
            started_ms: 10_000,
            nonce: Hash::digest(b"session-nonce-1"),
            mac_key_commitment: Hash::digest(b"mac-key-commitment-1"),
            mac_scope: MacScope::PerParticipant,
        },
        segment: SegmentCheckpoint {
            segment_seq: 0,
            prev_checkpoint: None,
            root: Hash::digest(b"segment-0-root"),
            event_count: 16,
            start_ms: 10_000,
            end_ms: 10_500,
            audit_blob: None,
        },
    }
}

#[test]
fn session_checkpoint_rejects_wrong_kind_and_empty_oversize_or_non_nfc_purpose() {
    assert!(is_checkpoint_kind(CHECKPOINT_KIND));
    assert!(!is_checkpoint_kind("session.frame"));

    let base = valid_checkpoint();
    check_session_checkpoint(CHECKPOINT_KIND, &base).expect("valid base");

    assert!(matches!(
        check_session_checkpoint("chat.message", &base),
        Err(CheckpointError::KindMismatch { .. })
    ));

    let mut empty_purpose = base.clone();
    empty_purpose.header.purpose.clear();
    assert!(matches!(
        check_session_checkpoint(CHECKPOINT_KIND, &empty_purpose),
        Err(CheckpointError::Field(_))
    ));

    let mut oversize_purpose = base.clone();
    oversize_purpose.header.purpose = "a".repeat(MAX_PURPOSE_BYTES + 1);
    assert!(matches!(
        check_session_checkpoint(CHECKPOINT_KIND, &oversize_purpose),
        Err(CheckpointError::Field(_))
    ));

    // NFD decomposed "e" + combining acute accent is not NFC and must be rejected.
    let mut non_nfc_purpose = base;
    non_nfc_purpose.header.purpose = "cafe\u{0301}".to_owned();
    assert!(matches!(
        check_session_checkpoint(CHECKPOINT_KIND, &non_nfc_purpose),
        Err(CheckpointError::Field(_))
    ));
}

#[test]
fn session_checkpoint_rejects_empty_duplicate_or_excess_participants() {
    let mut empty = valid_checkpoint();
    empty.header.participants.clear();
    assert!(matches!(
        check_session_checkpoint(CHECKPOINT_KIND, &empty),
        Err(CheckpointError::Field(_))
    ));

    let mut duplicate = valid_checkpoint();
    duplicate.header.participants = vec![participant(7), participant(7)];
    assert!(matches!(
        check_session_checkpoint(CHECKPOINT_KIND, &duplicate),
        Err(CheckpointError::Field(_))
    ));

    let mut too_many = valid_checkpoint();
    too_many.header.participants = (0..=(MAX_PARTICIPANTS as u8)).map(participant).collect();
    assert_eq!(too_many.header.participant_count(), MAX_PARTICIPANTS + 1);
    assert!(matches!(
        check_session_checkpoint(CHECKPOINT_KIND, &too_many),
        Err(CheckpointError::Field(_))
    ));
}

#[test]
fn session_checkpoint_enforces_segment_chain_predecessor_rules() {
    let mut seq0_with_prev = valid_checkpoint();
    seq0_with_prev.segment.segment_seq = 0;
    seq0_with_prev.segment.prev_checkpoint = Some(Hash::digest(b"unexpected-prev"));
    assert!(matches!(
        check_session_checkpoint(CHECKPOINT_KIND, &seq0_with_prev),
        Err(CheckpointError::Field(_))
    ));

    let mut seq1_missing_prev = valid_checkpoint();
    seq1_missing_prev.segment.segment_seq = 1;
    seq1_missing_prev.segment.prev_checkpoint = None;
    assert!(matches!(
        check_session_checkpoint(CHECKPOINT_KIND, &seq1_missing_prev),
        Err(CheckpointError::Field(_))
    ));

    let mut seq1_linked = seq1_missing_prev;
    seq1_linked.segment.prev_checkpoint = Some(Hash::digest(b"cp-0"));
    check_session_checkpoint(CHECKPOINT_KIND, &seq1_linked).expect("linked segment 1");
}

#[test]
fn session_checkpoint_rejects_clock_regression_before_session_or_segment_start() {
    let mut before_session = valid_checkpoint();
    before_session.segment.start_ms = before_session.header.started_ms - 1;
    assert!(matches!(
        check_session_checkpoint(CHECKPOINT_KIND, &before_session),
        Err(CheckpointError::Field(_))
    ));

    let mut end_before_start = valid_checkpoint();
    end_before_start.segment.start_ms = 12_000;
    end_before_start.segment.end_ms = 11_999;
    assert_eq!(end_before_start.segment.duration_ms(), 0);
    assert!(matches!(
        check_session_checkpoint(CHECKPOINT_KIND, &end_before_start),
        Err(CheckpointError::Field(_))
    ));
}

#[test]
fn checkpoint_policy_due_thresholds_and_audit_blob_presence() {
    let policy = CheckpointPolicy::default();
    assert!(!policy.is_due(
        DEFAULT_CHECKPOINT_EVENT_LIMIT - 1,
        DEFAULT_CHECKPOINT_INTERVAL_MS - 1
    ));
    assert!(policy.is_due(DEFAULT_CHECKPOINT_EVENT_LIMIT, 0));
    assert!(policy.is_due(0, DEFAULT_CHECKPOINT_INTERVAL_MS));

    let mut cp = valid_checkpoint();
    assert!(!cp.segment.has_audit_blob());
    cp.segment.audit_blob = Some(Hash::digest(b"audit-blob-0"));
    assert!(cp.segment.has_audit_blob());
    assert_eq!(cp.segment.duration_ms(), 500);
}
