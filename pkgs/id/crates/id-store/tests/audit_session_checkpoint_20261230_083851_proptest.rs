#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
//! Additive audit property-based test suite for `id_store::session_checkpoint`
//! (Refs #2036, #3794, #2034, #20411, #5884, #4405).
//!
//! Validates invariants across `check_session_checkpoint`, `CheckpointPolicy`,
//! `SessionHeader`, and `SegmentCheckpoint`:
//! - Event kind gating (`CHECKPOINT_KIND` vs arbitrary non-matching kinds)
//! - UTF-8 byte-length boundaries (`MAX_PURPOSE_BYTES`, including multi-byte
//!   NFC characters), empty purpose rejection, and NFD non-NFC rejection
//! - Participant count boundaries (`0`, `1..=MAX_PARTICIPANTS`, `MAX_PARTICIPANTS + 1`)
//!   and arbitrary-index duplicate detection
//! - Segment sequence and predecessor coupling (`0 <-> None`, `seq > 0 <-> Some`,
//!   including `u64::MAX`)
//! - Monotonic time bounds (`started_ms <= start_ms <= end_ms`) and saturating
//!   `SegmentCheckpoint::duration_ms()`
//! - `CheckpointPolicy::is_due` threshold equivalence and monotonicity
//! - Lossless `serde_json` round-trips for valid `SessionCheckpoint` payloads

use id_store::session_checkpoint::{
    CHECKPOINT_KIND, CheckpointError, CheckpointPolicy, DEFAULT_CHECKPOINT_EVENT_LIMIT,
    DEFAULT_CHECKPOINT_INTERVAL_MS, MAX_PARTICIPANTS, MAX_PURPOSE_BYTES, MacScope,
    SegmentCheckpoint, SessionCheckpoint, SessionHeader, check_session_checkpoint,
    is_checkpoint_kind,
};
use p2panda_core::{Hash, SigningKey, VerifyingKey};
use proptest::prelude::*;

fn participant_from_index(idx: u8) -> VerifyingKey {
    let mut seed = [0u8; 32];
    seed[0] = idx;
    seed[31] = idx.wrapping_mul(37).wrapping_add(11);
    SigningKey::from_bytes(&seed).verifying_key()
}

fn arb_hash() -> impl Strategy<Value = Hash> {
    prop::collection::vec(any::<u8>(), 1..=32).prop_map(|bytes| Hash::digest(&bytes))
}

fn arb_mac_scope() -> impl Strategy<Value = MacScope> {
    prop_oneof![Just(MacScope::Shared), Just(MacScope::PerParticipant)]
}

fn arb_valid_checkpoint() -> impl Strategy<Value = SessionCheckpoint> {
    (
        arb_hash(),
        "[a-zA-Z0-9 _./:-]{1,64}",
        1usize..=8usize,
        0u8..=180u8,
        prop_oneof![
            Just((0u64, 0u64, 0u64)),
            Just((u64::MAX, u64::MAX, u64::MAX)),
            (0u64..1_000_000u64, 0u64..1_000_000u64, 0u64..1_000_000u64).prop_map(|(a, b, c)| {
                let start = a.saturating_add(b);
                let end = start.saturating_add(c);
                (a, start, end)
            }),
        ],
        arb_hash(),
        arb_hash(),
        arb_mac_scope(),
        prop_oneof![
            Just((0u64, None)),
            (1u64..=u64::MAX, arb_hash()).prop_map(|(seq, prev)| (seq, Some(prev))),
        ],
        arb_hash(),
        any::<u64>(),
        prop::option::of(arb_hash()),
    )
        .prop_map(
            |(
                session_id,
                purpose,
                count,
                base_idx,
                (started_ms, start_ms, end_ms),
                nonce,
                mac_key_commitment,
                mac_scope,
                (segment_seq, prev_checkpoint),
                root,
                event_count,
                audit_blob,
            )| {
                let participants: Vec<VerifyingKey> = (0..count)
                    .map(|offset| {
                        let offset_u8 = u8::try_from(offset).unwrap();
                        participant_from_index(base_idx.wrapping_add(offset_u8))
                    })
                    .collect();
                SessionCheckpoint {
                    header: SessionHeader {
                        session_id,
                        purpose,
                        participants,
                        started_ms,
                        nonce,
                        mac_key_commitment,
                        mac_scope,
                    },
                    segment: SegmentCheckpoint {
                        segment_seq,
                        prev_checkpoint,
                        root,
                        event_count,
                        start_ms,
                        end_ms,
                        audit_blob,
                    },
                }
            },
        )
}

proptest! {
    #[test]
    fn prop_valid_checkpoint_passes_and_roundtrips_json(cp in arb_valid_checkpoint()) {
        prop_assert!(is_checkpoint_kind(CHECKPOINT_KIND));
        prop_assert!(check_session_checkpoint(CHECKPOINT_KIND, &cp).is_ok());
        prop_assert_eq!(cp.header.participant_count(), cp.header.participants.len());
        prop_assert_eq!(cp.segment.duration_ms(), cp.segment.end_ms - cp.segment.start_ms);
        prop_assert_eq!(cp.segment.has_audit_blob(), cp.segment.audit_blob.is_some());

        let json = serde_json::to_vec(&cp).unwrap();
        let decoded: SessionCheckpoint = serde_json::from_slice(&json).unwrap();
        prop_assert_eq!(&decoded, &cp);
        prop_assert!(check_session_checkpoint(CHECKPOINT_KIND, &decoded).is_ok());
    }

    #[test]
    fn prop_non_checkpoint_kind_returns_kind_mismatch(
        cp in arb_valid_checkpoint(),
        kind in "[a-zA-Z0-9._/-]{0,32}",
    ) {
        prop_assume!(kind != CHECKPOINT_KIND);
        prop_assert!(!is_checkpoint_kind(&kind));
        let err = check_session_checkpoint(&kind, &cp).unwrap_err();
        prop_assert!(!err.to_string().is_empty());
        prop_assert_eq!(err, CheckpointError::KindMismatch { kind });
    }

    #[test]
    fn prop_purpose_byte_length_and_nfc_boundaries(
        cp_base in arb_valid_checkpoint(),
        extra_bytes in 1usize..=64usize,
        nfd_suffix in "[a-z0-9]{0,16}",
    ) {
        // Empty purpose is rejected.
        let mut empty_cp = cp_base.clone();
        empty_cp.header.purpose.clear();
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &empty_cp),
            Err(CheckpointError::Field(_))
        ));

        // Exact MAX_PURPOSE_BYTES passes (both ASCII and 2-byte NFC UTF-8).
        let mut exact_ascii = cp_base.clone();
        exact_ascii.header.purpose = "a".repeat(MAX_PURPOSE_BYTES);
        prop_assert!(check_session_checkpoint(CHECKPOINT_KIND, &exact_ascii).is_ok());

        let mut exact_utf8 = cp_base.clone();
        exact_utf8.header.purpose = "\u{00E9}".repeat(MAX_PURPOSE_BYTES / 2);
        prop_assert_eq!(exact_utf8.header.purpose.len(), MAX_PURPOSE_BYTES);
        prop_assert!(check_session_checkpoint(CHECKPOINT_KIND, &exact_utf8).is_ok());

        // Over MAX_PURPOSE_BYTES fails (ASCII and multi-byte UTF-8).
        let mut over_ascii = cp_base.clone();
        over_ascii.header.purpose = "a".repeat(MAX_PURPOSE_BYTES + extra_bytes);
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &over_ascii),
            Err(CheckpointError::Field(_))
        ));

        let mut over_utf8 = cp_base.clone();
        over_utf8.header.purpose = "\u{00E9}".repeat((MAX_PURPOSE_BYTES / 2) + 1);
        prop_assert!(over_utf8.header.purpose.len() > MAX_PURPOSE_BYTES);
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &over_utf8),
            Err(CheckpointError::Field(_))
        ));

        // Non-NFC (NFD decomposed e + combining acute accent) is rejected.
        let mut nfd_cp = cp_base;
        nfd_cp.header.purpose = format!("e\u{0301}{nfd_suffix}");
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &nfd_cp),
            Err(CheckpointError::Field(_))
        ));
    }

    #[test]
    fn prop_participant_count_limits_and_duplicate_positions(
        cp_base in arb_valid_checkpoint(),
        dup_src_idx in 0usize..=63usize,
        dup_dst_idx in 0usize..=63usize,
    ) {
        // Exact MAX_PARTICIPANTS distinct keys passes.
        let distinct_64: Vec<VerifyingKey> = (0u8..64u8).map(participant_from_index).collect();
        prop_assert_eq!(distinct_64.len(), MAX_PARTICIPANTS);
        let mut max_cp = cp_base.clone();
        max_cp.header.participants = distinct_64.clone();
        prop_assert!(check_session_checkpoint(CHECKPOINT_KIND, &max_cp).is_ok());

        // MAX_PARTICIPANTS + 1 distinct keys fails.
        let mut over_cp = cp_base.clone();
        over_cp.header.participants = distinct_64;
        over_cp.header.participants.push(participant_from_index(64));
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &over_cp),
            Err(CheckpointError::Field(_))
        ));

        // Duplicating any participant at any distinct pair of positions fails.
        prop_assume!(dup_src_idx != dup_dst_idx);
        let mut dup_cp = cp_base;
        let mut keys: Vec<VerifyingKey> = (0u8..64u8).map(participant_from_index).collect();
        keys[dup_dst_idx] = keys[dup_src_idx];
        dup_cp.header.participants = keys;
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &dup_cp),
            Err(CheckpointError::Field(_))
        ));
    }

    #[test]
    fn prop_segment_seq_and_predecessor_coupling(
        cp_base in arb_valid_checkpoint(),
        nonzero_seq in 1u64..=u64::MAX,
        prev_hash in arb_hash(),
    ) {
        let mut zero_with_prev = cp_base.clone();
        zero_with_prev.segment.segment_seq = 0;
        zero_with_prev.segment.prev_checkpoint = Some(prev_hash);
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &zero_with_prev),
            Err(CheckpointError::Field(_))
        ));

        let mut nonzero_without_prev = cp_base.clone();
        nonzero_without_prev.segment.segment_seq = nonzero_seq;
        nonzero_without_prev.segment.prev_checkpoint = None;
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &nonzero_without_prev),
            Err(CheckpointError::Field(_))
        ));

        let mut nonzero_with_prev = cp_base;
        nonzero_with_prev.segment.segment_seq = nonzero_seq;
        nonzero_with_prev.segment.prev_checkpoint = Some(prev_hash);
        prop_assert!(check_session_checkpoint(CHECKPOINT_KIND, &nonzero_with_prev).is_ok());
    }

    #[test]
    fn prop_time_bounds_rejection_and_duration_saturation(
        cp_base in arb_valid_checkpoint(),
        started_ms in 1u64..10_000_000u64,
        before_delta in 1u64..10_000u64,
    ) {
        // Segment starting before session started_ms is rejected.
        let mut early_start = cp_base.clone();
        early_start.header.started_ms = started_ms;
        early_start.segment.start_ms = started_ms.saturating_sub(before_delta);
        if early_start.segment.start_ms == started_ms {
            early_start.segment.start_ms = started_ms - 1;
        }
        early_start.segment.end_ms = started_ms;
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &early_start),
            Err(CheckpointError::Field(_))
        ));

        // Segment ending before it starts is rejected, and duration_ms saturates at 0.
        let mut backwards_end = cp_base;
        backwards_end.header.started_ms = started_ms;
        backwards_end.segment.start_ms = started_ms.saturating_add(before_delta);
        backwards_end.segment.end_ms = started_ms;
        prop_assert_eq!(backwards_end.segment.duration_ms(), 0);
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &backwards_end),
            Err(CheckpointError::Field(_))
        ));
    }

    #[test]
    fn prop_checkpoint_policy_is_due_thresholds_and_monotonicity(
        event_limit in any::<u64>(),
        interval_ms in any::<u64>(),
        event_count in any::<u64>(),
        elapsed_ms in any::<u64>(),
        extra_events in 0u64..1000u64,
        extra_ms in 0u64..1000u64,
    ) {
        let defaults = CheckpointPolicy::default();
        prop_assert_eq!(defaults.event_limit, DEFAULT_CHECKPOINT_EVENT_LIMIT);
        prop_assert_eq!(defaults.interval_ms, DEFAULT_CHECKPOINT_INTERVAL_MS);

        let policy = CheckpointPolicy {
            event_limit,
            interval_ms,
        };
        let due = policy.is_due(event_count, elapsed_ms);
        prop_assert_eq!(due, event_count >= event_limit || elapsed_ms >= interval_ms);

        // Monotonicity: increasing event_count or elapsed_ms can never turn due from true to false.
        if due {
            prop_assert!(policy.is_due(
                event_count.saturating_add(extra_events),
                elapsed_ms.saturating_add(extra_ms),
            ));
        }
    }
}
