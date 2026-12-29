#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::session_checkpoint::{
    CHECKPOINT_KIND, CheckpointError, CheckpointPolicy, MAX_PARTICIPANTS, MAX_PURPOSE_BYTES,
    MacScope, SegmentCheckpoint, SessionCheckpoint, SessionHeader, check_session_checkpoint,
    is_checkpoint_kind,
};
use p2panda_core::{Hash, SigningKey, VerifyingKey};
use proptest::prelude::*;

fn participant(seed: u8) -> VerifyingKey {
    SigningKey::from_bytes(&[seed; 32]).verifying_key()
}

fn valid_checkpoint(
    purpose: String,
    participant_count: usize,
    started_ms: u64,
    start_delta: u64,
    dur_ms: u64,
    segment_seq: u64,
    has_audit: bool,
    shared_mac: bool,
) -> SessionCheckpoint {
    let start_ms = started_ms.saturating_add(start_delta);
    let end_ms = start_ms.saturating_add(dur_ms);
    let participants = (1..=participant_count)
        .map(|i| participant(u8::try_from(i).unwrap()))
        .collect();
    SessionCheckpoint {
        header: SessionHeader {
            session_id: Hash::digest(b"session-id"),
            purpose,
            participants,
            started_ms,
            nonce: Hash::digest(b"nonce"),
            mac_key_commitment: Hash::digest(b"mac-key"),
            mac_scope: if shared_mac {
                MacScope::Shared
            } else {
                MacScope::PerParticipant
            },
        },
        segment: SegmentCheckpoint {
            segment_seq,
            prev_checkpoint: (segment_seq > 0).then(|| Hash::digest(segment_seq.to_be_bytes())),
            root: Hash::digest(b"segment-root"),
            event_count: 16,
            start_ms,
            end_ms,
            audit_blob: has_audit.then(|| Hash::digest(b"audit-blob")),
        },
    }
}

proptest! {
    #[test]
    fn prop_valid_checkpoints_accept_and_serde_roundtrip(
        purpose in "[a-zA-Z0-9 _.-]{1,64}",
        participant_count in 1usize..=8,
        started_ms in 0u64..1_000_000,
        start_delta in 0u64..10_000,
        dur_ms in 0u64..10_000,
        segment_seq in 0u64..20,
        has_audit in any::<bool>(),
        shared_mac in any::<bool>(),
    ) {
        let cp = valid_checkpoint(
            purpose,
            participant_count,
            started_ms,
            start_delta,
            dur_ms,
            segment_seq,
            has_audit,
            shared_mac,
        );
        prop_assert!(is_checkpoint_kind(CHECKPOINT_KIND));
        prop_assert!(check_session_checkpoint(CHECKPOINT_KIND, &cp).is_ok());
        prop_assert_eq!(cp.header.participant_count(), participant_count);
        prop_assert_eq!(cp.segment.duration_ms(), cp.segment.end_ms - cp.segment.start_ms);
        prop_assert_eq!(cp.segment.has_audit_blob(), has_audit);

        let json = serde_json::to_string(&cp).unwrap();
        let back: SessionCheckpoint = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(&back, &cp);
        prop_assert!(check_session_checkpoint(CHECKPOINT_KIND, &back).is_ok());
    }

    #[test]
    fn prop_checkpoint_policy_is_due_exact_disjunction(
        event_limit in 0u64..1000,
        interval_ms in 0u64..10_000,
        event_count in 0u64..1000,
        elapsed_ms in 0u64..10_000,
    ) {
        let policy = CheckpointPolicy {
            event_limit,
            interval_ms,
        };
        let expected = event_count >= event_limit || elapsed_ms >= interval_ms;
        prop_assert_eq!(policy.is_due(event_count, elapsed_ms), expected);
    }

    #[test]
    fn prop_purpose_length_empty_and_non_nfc_rejected(
        extra_bytes in 1usize..=16,
    ) {
        let mut empty_cp = valid_checkpoint("ok".to_owned(), 1, 100, 0, 10, 0, false, true);
        empty_cp.header.purpose.clear();
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &empty_cp),
            Err(CheckpointError::Field(_))
        ));

        let mut too_long = valid_checkpoint("ok".to_owned(), 1, 100, 0, 10, 0, false, true);
        too_long.header.purpose = "a".repeat(MAX_PURPOSE_BYTES + extra_bytes);
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &too_long),
            Err(CheckpointError::Field(_))
        ));

        let mut non_nfc = valid_checkpoint("ok".to_owned(), 1, 100, 0, 10, 0, false, true);
        non_nfc.header.purpose = "cafe\u{0301}".to_owned();
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &non_nfc),
            Err(CheckpointError::Field(_))
        ));
    }

    #[test]
    fn prop_participant_bounds_duplicates_and_time_order_rejected(
        started_ms in 10u64..10_000,
        seq in 1u64..100,
        bad_kind in "[a-z]{1,12}",
    ) {
        prop_assume!(bad_kind != CHECKPOINT_KIND);
        let base = valid_checkpoint("sync".to_owned(), 2, started_ms, 5, 10, 0, false, false);

        prop_assert_eq!(
            check_session_checkpoint(&bad_kind, &base).unwrap_err(),
            CheckpointError::KindMismatch { kind: bad_kind }
        );

        let mut dup = base.clone();
        dup.header.participants.push(participant(1));
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &dup),
            Err(CheckpointError::Field(_))
        ));

        let mut too_many = base.clone();
        too_many.header.participants = (1..=(MAX_PARTICIPANTS + 1))
            .map(|i| participant(u8::try_from(i).unwrap()))
            .collect();
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &too_many),
            Err(CheckpointError::Field(_))
        ));

        let mut early_start = base.clone();
        early_start.segment.start_ms = started_ms - 1;
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &early_start),
            Err(CheckpointError::Field(_))
        ));

        let mut backwards = base.clone();
        backwards.segment.end_ms = backwards.segment.start_ms - 1;
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &backwards),
            Err(CheckpointError::Field(_))
        ));

        let mut seq0_prev = base.clone();
        seq0_prev.segment.prev_checkpoint = Some(Hash::digest(b"prev"));
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &seq0_prev),
            Err(CheckpointError::Field(_))
        ));

        let mut missing_prev = base;
        missing_prev.segment.segment_seq = seq;
        missing_prev.segment.prev_checkpoint = None;
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &missing_prev),
            Err(CheckpointError::Field(_))
        ));
    }
}
