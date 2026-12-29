//! Defensive offline-replay verification tests for `id_store::session_checkpoint`.
//!
//! Covers carrying-event kind substitution, non-NFC and over-length purpose spoofing,
//! duplicate or over-cap participant injection, segment predecessor chain splicing,
//! backward/pre-session timestamp tampering, and policy boundary determinism (`#3794`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use p2panda_core::{Hash, SigningKey, VerifyingKey};

use id_store::session_checkpoint::{
    CHECKPOINT_KIND, CheckpointError, CheckpointPolicy, DEFAULT_CHECKPOINT_EVENT_LIMIT,
    DEFAULT_CHECKPOINT_INTERVAL_MS, MAX_PARTICIPANTS, MAX_PURPOSE_BYTES, MacScope,
    SegmentCheckpoint, SessionCheckpoint, SessionHeader, check_session_checkpoint,
    is_checkpoint_kind,
};

fn participant(seed: u8) -> VerifyingKey {
    SigningKey::from_bytes(&[seed; 32]).verifying_key()
}

fn valid_checkpoint() -> SessionCheckpoint {
    SessionCheckpoint {
        header: SessionHeader {
            session_id: Hash::digest(b"offline-replay-session"),
            purpose: "whiteboard sync".to_owned(),
            participants: vec![participant(1), participant(2)],
            started_ms: 10_000,
            nonce: Hash::digest(b"session-nonce"),
            mac_key_commitment: Hash::digest(b"mac-commitment"),
            mac_scope: MacScope::PerParticipant,
        },
        segment: SegmentCheckpoint {
            segment_seq: 0,
            prev_checkpoint: None,
            root: Hash::digest(b"segment-0-root"),
            event_count: 128,
            start_ms: 10_000,
            end_ms: 11_500,
            audit_blob: None,
        },
    }
}

#[test]
fn offline_replay_rejects_wrong_carrying_event_kind() {
    let cp = valid_checkpoint();
    assert!(is_checkpoint_kind(CHECKPOINT_KIND));
    assert!(!is_checkpoint_kind("session.checkpoint.v2"));
    assert!(!is_checkpoint_kind(""));

    let err = check_session_checkpoint("chat.message", &cp).unwrap_err();
    assert!(matches!(
        err,
        CheckpointError::KindMismatch { ref kind } if kind == "chat.message"
    ));
}

#[test]
fn offline_replay_rejects_empty_non_nfc_and_oversized_purpose() {
    let mut empty = valid_checkpoint();
    empty.header.purpose.clear();
    assert!(matches!(
        check_session_checkpoint(CHECKPOINT_KIND, &empty),
        Err(CheckpointError::Field(_))
    ));

    // Decomposed NFD string ("e" + U+0301 combining acute accent) must fail NFC check.
    let mut non_nfc = valid_checkpoint();
    non_nfc.header.purpose = "re\u{0301}sum\u{0301}e".to_owned();
    assert!(matches!(
        check_session_checkpoint(CHECKPOINT_KIND, &non_nfc),
        Err(CheckpointError::Field(_))
    ));

    // Exact MAX_PURPOSE_BYTES succeeds; MAX_PURPOSE_BYTES + 1 fails.
    let mut exact = valid_checkpoint();
    exact.header.purpose = "a".repeat(MAX_PURPOSE_BYTES);
    assert!(check_session_checkpoint(CHECKPOINT_KIND, &exact).is_ok());

    let mut too_long = valid_checkpoint();
    too_long.header.purpose = "a".repeat(MAX_PURPOSE_BYTES + 1);
    assert!(matches!(
        check_session_checkpoint(CHECKPOINT_KIND, &too_long),
        Err(CheckpointError::Field(_))
    ));
}

#[test]
fn offline_replay_rejects_empty_duplicate_and_over_cap_participants() {
    let mut empty = valid_checkpoint();
    empty.header.participants.clear();
    assert!(matches!(
        check_session_checkpoint(CHECKPOINT_KIND, &empty),
        Err(CheckpointError::Field(_))
    ));

    let mut duplicate = valid_checkpoint();
    duplicate.header.participants.push(participant(2));
    assert!(matches!(
        check_session_checkpoint(CHECKPOINT_KIND, &duplicate),
        Err(CheckpointError::Field(_))
    ));

    // Exactly MAX_PARTICIPANTS distinct keys succeeds; MAX_PARTICIPANTS + 1 fails.
    let mut at_cap = valid_checkpoint();
    at_cap.header.participants = (1u8..=(MAX_PARTICIPANTS as u8)).map(participant).collect();
    assert_eq!(at_cap.header.participant_count(), MAX_PARTICIPANTS);
    assert!(check_session_checkpoint(CHECKPOINT_KIND, &at_cap).is_ok());

    let mut over_cap = at_cap;
    over_cap.header.participants.push(participant(200));
    assert!(matches!(
        check_session_checkpoint(CHECKPOINT_KIND, &over_cap),
        Err(CheckpointError::Field(_))
    ));
}

#[test]
fn offline_replay_enforces_segment_predecessor_chain_rules() {
    // Segment 0 with a fabricated predecessor must be rejected.
    let mut seg0_with_prev = valid_checkpoint();
    seg0_with_prev.segment.segment_seq = 0;
    seg0_with_prev.segment.prev_checkpoint = Some(Hash::digest(b"forged-prev"));
    assert!(matches!(
        check_session_checkpoint(CHECKPOINT_KIND, &seg0_with_prev),
        Err(CheckpointError::Field(_))
    ));

    // Segment > 0 with missing predecessor must be rejected.
    let mut seg1_without_prev = valid_checkpoint();
    seg1_without_prev.segment.segment_seq = 1;
    seg1_without_prev.segment.prev_checkpoint = None;
    assert!(matches!(
        check_session_checkpoint(CHECKPOINT_KIND, &seg1_without_prev),
        Err(CheckpointError::Field(_))
    ));

    // Segment 1 with predecessor and Shared MAC scope passes cleanly.
    let mut seg1_valid = valid_checkpoint();
    seg1_valid.header.mac_scope = MacScope::Shared;
    seg1_valid.segment.segment_seq = 1;
    seg1_valid.segment.prev_checkpoint = Some(Hash::digest(b"seg0-checkpoint"));
    assert!(check_session_checkpoint(CHECKPOINT_KIND, &seg1_valid).is_ok());
}

#[test]
fn offline_replay_rejects_pre_session_and_reversed_segment_timestamps() {
    let mut before_session = valid_checkpoint();
    before_session.segment.start_ms = before_session.header.started_ms - 1;
    before_session.segment.end_ms = before_session.header.started_ms + 500;
    assert!(matches!(
        check_session_checkpoint(CHECKPOINT_KIND, &before_session),
        Err(CheckpointError::Field(_))
    ));

    let mut reversed = valid_checkpoint();
    reversed.segment.start_ms = 12_000;
    reversed.segment.end_ms = 11_999;
    assert!(matches!(
        check_session_checkpoint(CHECKPOINT_KIND, &reversed),
        Err(CheckpointError::Field(_))
    ));

    // Zero-duration segment at exact session start is valid.
    let mut instant = valid_checkpoint();
    instant.segment.start_ms = instant.header.started_ms;
    instant.segment.end_ms = instant.header.started_ms;
    assert!(check_session_checkpoint(CHECKPOINT_KIND, &instant).is_ok());
    assert_eq!(instant.segment.duration_ms(), 0);
}

#[test]
fn offline_replay_checkpoint_policy_and_observability_boundaries() {
    let policy = CheckpointPolicy::default();
    assert_eq!(policy.event_limit, DEFAULT_CHECKPOINT_EVENT_LIMIT);
    assert_eq!(policy.interval_ms, DEFAULT_CHECKPOINT_INTERVAL_MS);

    assert!(!policy.is_due(
        DEFAULT_CHECKPOINT_EVENT_LIMIT - 1,
        DEFAULT_CHECKPOINT_INTERVAL_MS - 1
    ));
    assert!(policy.is_due(DEFAULT_CHECKPOINT_EVENT_LIMIT, 0));
    assert!(policy.is_due(0, DEFAULT_CHECKPOINT_INTERVAL_MS));

    let mut cp = valid_checkpoint();
    assert!(!cp.segment.has_audit_blob());
    assert_eq!(cp.segment.duration_ms(), 1_500);
    cp.segment.audit_blob = Some(Hash::digest(b"audit-payload"));
    assert!(cp.segment.has_audit_blob());
}
