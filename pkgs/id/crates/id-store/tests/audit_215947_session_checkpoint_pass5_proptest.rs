//! Pass 5 Batch 20 (`215947`) property-based audit tests for `id_store::session_checkpoint`.
//!
//! Covers `CheckpointPolicy::is_due`, `is_checkpoint_kind`, `SessionHeader` and
//! `SegmentCheckpoint` helpers, `check_session_checkpoint` validation boundaries,
//! and serde JSON round-trips.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_store::session_checkpoint::{
    CHECKPOINT_KIND, CheckpointError, CheckpointPolicy, DEFAULT_CHECKPOINT_EVENT_LIMIT,
    DEFAULT_CHECKPOINT_INTERVAL_MS, MAX_PARTICIPANTS, MAX_PURPOSE_BYTES, MacScope,
    SegmentCheckpoint, SessionCheckpoint, SessionHeader, check_session_checkpoint,
    is_checkpoint_kind,
};
use p2panda_core::{Hash, VerifyingKey};
use proptest::prelude::*;

fn vk_from_seed(seed: [u8; 32]) -> Result<VerifyingKey, TestCaseError> {
    let raw = SigningKey::from_bytes(&seed).verifying_key().to_bytes();
    VerifyingKey::from_bytes(&raw)
        .map_err(|err| TestCaseError::fail(format!("VerifyingKey::from_bytes failed: {err}")))
}

fn sample_checkpoint(
    purpose: String,
    participants: Vec<VerifyingKey>,
    started_ms: u64,
    start_ms: u64,
    end_ms: u64,
    segment_seq: u64,
    prev_checkpoint: Option<Hash>,
    audit_blob: Option<Hash>,
    shared_scope: bool,
) -> SessionCheckpoint {
    SessionCheckpoint {
        header: SessionHeader {
            session_id: Hash::from_bytes([1_u8; 32]),
            purpose,
            participants,
            started_ms,
            nonce: Hash::from_bytes([2_u8; 32]),
            mac_key_commitment: Hash::from_bytes([3_u8; 32]),
            mac_scope: if shared_scope {
                MacScope::Shared
            } else {
                MacScope::PerParticipant
            },
        },
        segment: SegmentCheckpoint {
            segment_seq,
            prev_checkpoint,
            root: Hash::from_bytes([4_u8; 32]),
            event_count: 10,
            start_ms,
            end_ms,
            audit_blob,
        },
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn checkpoint_policy_and_kind_predicate_hold(
        event_limit in any::<u64>(),
        interval_ms in any::<u64>(),
        event_count in any::<u64>(),
        elapsed_ms in any::<u64>(),
        other_kind in "[a-z.]{1,32}",
    ) {
        let default_policy = CheckpointPolicy::default();
        prop_assert_eq!(default_policy.event_limit, DEFAULT_CHECKPOINT_EVENT_LIMIT);
        prop_assert_eq!(default_policy.interval_ms, DEFAULT_CHECKPOINT_INTERVAL_MS);

        let policy = CheckpointPolicy {
            event_limit,
            interval_ms,
        };
        prop_assert_eq!(
            policy.is_due(event_count, elapsed_ms),
            event_count >= event_limit || elapsed_ms >= interval_ms
        );

        prop_assert!(is_checkpoint_kind(CHECKPOINT_KIND));
        if other_kind != CHECKPOINT_KIND {
            prop_assert!(!is_checkpoint_kind(&other_kind));
        }
    }

    #[test]
    fn valid_checkpoint_passes_validation_and_roundtrips_json(
        purpose in "[a-zA-Z0-9 _-]{1,64}",
        seeds in prop::collection::vec(any::<[u8; 32]>(), 1..=6),
        started_ms in 0_u64..=10_000_000_u64,
        start_offset in 0_u64..=10_000_u64,
        duration in 0_u64..=10_000_u64,
        segment_seq in 0_u64..=100_u64,
        has_audit in any::<bool>(),
        shared_scope in any::<bool>(),
    ) {
        let mut unique_seeds = BTreeSet::new();
        let mut participants = Vec::new();
        for seed in seeds {
            if unique_seeds.insert(seed) {
                participants.push(vk_from_seed(seed)?);
            }
        }
        prop_assume!(!participants.is_empty());

        let start_ms = started_ms.saturating_add(start_offset);
        let end_ms = start_ms.saturating_add(duration);
        let prev = if segment_seq == 0 {
            None
        } else {
            Some(Hash::from_bytes([9_u8; 32]))
        };
        let audit_blob = if has_audit {
            Some(Hash::from_bytes([7_u8; 32]))
        } else {
            None
        };

        let cp = sample_checkpoint(
            purpose,
            participants.clone(),
            started_ms,
            start_ms,
            end_ms,
            segment_seq,
            prev,
            audit_blob,
            shared_scope,
        );

        prop_assert_eq!(cp.header.participant_count(), participants.len());
        prop_assert_eq!(cp.segment.duration_ms(), duration);
        prop_assert_eq!(cp.segment.has_audit_blob(), has_audit);
        prop_assert!(check_session_checkpoint(CHECKPOINT_KIND, &cp).is_ok());

        let encoded = serde_json::to_string(&cp)
            .map_err(|err| TestCaseError::fail(format!("serde_json::to_string failed: {err}")))?;
        let decoded: SessionCheckpoint = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(format!("serde_json::from_str failed: {err}")))?;
        prop_assert_eq!(decoded, cp);
    }

    #[test]
    fn invalid_kind_purpose_and_participant_rules_are_rejected(
        seed in any::<[u8; 32]>(),
        bad_kind in "[a-z]{1,12}",
        extra_bytes in 1_usize..=32_usize,
    ) {
        prop_assume!(bad_kind != CHECKPOINT_KIND);
        let vk = vk_from_seed(seed)?;
        let valid = sample_checkpoint(
            "live-edit".to_owned(),
            vec![vk],
            100,
            100,
            200,
            0,
            None,
            None,
            true,
        );

        // Wrong kind => KindMismatch
        prop_assert_eq!(
            check_session_checkpoint(&bad_kind, &valid),
            Err(CheckpointError::KindMismatch { kind: bad_kind })
        );

        // Empty purpose => Field error
        let mut empty_purpose = valid.clone();
        empty_purpose.header.purpose.clear();
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &empty_purpose),
            Err(CheckpointError::Field(_))
        ));

        // Oversized purpose => Field error
        let mut oversized = valid.clone();
        oversized.header.purpose = "a".repeat(MAX_PURPOSE_BYTES + extra_bytes);
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &oversized),
            Err(CheckpointError::Field(_))
        ));

        // Non-NFC purpose => Field error
        let mut non_nfc = valid.clone();
        non_nfc.header.purpose = "cafe\u{0301}".to_owned();
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &non_nfc),
            Err(CheckpointError::Field(_))
        ));

        // Empty participants => Field error
        let mut no_parts = valid.clone();
        no_parts.header.participants.clear();
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &no_parts),
            Err(CheckpointError::Field(_))
        ));

        // Duplicate participant => Field error
        let mut dup_parts = valid.clone();
        dup_parts.header.participants = vec![vk, vk];
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &dup_parts),
            Err(CheckpointError::Field(_))
        ));

        // Over MAX_PARTICIPANTS => Field error
        let mut too_many = valid;
        too_many.header.participants = (0..=MAX_PARTICIPANTS)
            .map(|idx| {
                let mut s = [0_u8; 32];
                s[0..8].copy_from_slice(&(idx as u64).to_le_bytes());
                vk_from_seed(s)
            })
            .collect::<Result<Vec<_>, _>>()?;
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &too_many),
            Err(CheckpointError::Field(_))
        ));
    }

    #[test]
    fn segment_predecessor_and_time_bound_violations_are_rejected(
        seed in any::<[u8; 32]>(),
        nonzero_seq in 1_u64..=1_000_u64,
        started_ms in 10_u64..=10_000_u64,
        back_delta in 1_u64..=10_u64,
    ) {
        let vk = vk_from_seed(seed)?;

        // Segment 0 with predecessor => rejected
        let seg0_with_prev = sample_checkpoint(
            "relay".to_owned(),
            vec![vk],
            started_ms,
            started_ms,
            started_ms,
            0,
            Some(Hash::from_bytes([8_u8; 32])),
            None,
            true,
        );
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &seg0_with_prev),
            Err(CheckpointError::Field(_))
        ));

        // Nonzero segment without predecessor => rejected
        let seg_n_no_prev = sample_checkpoint(
            "relay".to_owned(),
            vec![vk],
            started_ms,
            started_ms,
            started_ms,
            nonzero_seq,
            None,
            None,
            false,
        );
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &seg_n_no_prev),
            Err(CheckpointError::Field(_))
        ));

        // Segment starting before session started_ms => rejected
        let early_start = sample_checkpoint(
            "relay".to_owned(),
            vec![vk],
            started_ms,
            started_ms.saturating_sub(back_delta),
            started_ms,
            0,
            None,
            None,
            true,
        );
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &early_start),
            Err(CheckpointError::Field(_))
        ));

        // Segment ending before it starts => rejected
        let reversed = sample_checkpoint(
            "relay".to_owned(),
            vec![vk],
            started_ms,
            started_ms.saturating_add(back_delta),
            started_ms,
            0,
            None,
            None,
            true,
        );
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &reversed),
            Err(CheckpointError::Field(_))
        ));
    }
}
