//! Property-based audit suite for `id_store::session_checkpoint`.
//!
//! Run telemetry:
//! - Active runtime model: Gemini (runtime only exposes generic name `Gemini`)
//! - UTC timestamp: 2026-12-24T21:39:56Z
//! - Local timestamp: 2026-12-24T15:39:56-06:00 (America/Chicago)
//! - Target module: `pkgs/id/crates/id-store/src/session_checkpoint.rs`
//!
//! Invariants covered:
//! 1. `CheckpointPolicy::is_due` threshold exactness and monotonicity.
//! 2. Valid `SessionCheckpoint` acceptance across arbitrary participant counts,
//!    NFC purposes, segment chains, `MacScope`, and `audit_blob`, plus exact
//!    observability helpers (`participant_count`, `duration_ms`, `has_audit_blob`).
//! 3. Rejection of wrong event kinds (`KindMismatch`) and invalid segment-0 /
//!    successor `prev_checkpoint` bindings (`Field`).
//! 4. Rejection of timestamp inversions, duplicate/empty participant sets, and
//!    empty or oversized purposes (`Field`).
//!
//! ABI drift-audit scope (Run 233, 2026-12-31T22:06:39Z):
//! Audited against `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` at `fec6c7446fcf`.
//! This file is a pure Rust `id-store` session checkpoint property-based test suite with no FFI exports,
//! host shims, or Roc platform bindings; zero ABI drift found (Refs #20792, Refs #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::session_checkpoint::{
    CHECKPOINT_KIND, CheckpointError, CheckpointPolicy, MAX_PARTICIPANTS, MAX_PURPOSE_BYTES,
    MacScope, SegmentCheckpoint, SessionCheckpoint, SessionHeader, check_session_checkpoint,
    is_checkpoint_kind,
};
use p2panda_core::{Hash, SigningKey, VerifyingKey};
use proptest::prelude::*;

fn participant_key(seed: u8) -> VerifyingKey {
    SigningKey::from_bytes(&[seed; 32]).verifying_key()
}

fn valid_checkpoint(
    purpose: String,
    seeds: &[u8],
    started_ms: u64,
    start_offset: u64,
    duration_ms: u64,
    segment_seq: u64,
    shared_mac: bool,
    has_audit: bool,
) -> SessionCheckpoint {
    let start_ms = started_ms.saturating_add(start_offset);
    let end_ms = start_ms.saturating_add(duration_ms);
    let participants = seeds.iter().copied().map(participant_key).collect();
    SessionCheckpoint {
        header: SessionHeader {
            session_id: Hash::digest(b"audit-session-id"),
            purpose,
            participants,
            started_ms,
            nonce: Hash::digest(b"audit-nonce"),
            mac_key_commitment: Hash::digest(b"audit-mac-key"),
            mac_scope: if shared_mac {
                MacScope::Shared
            } else {
                MacScope::PerParticipant
            },
        },
        segment: SegmentCheckpoint {
            segment_seq,
            prev_checkpoint: if segment_seq == 0 {
                None
            } else {
                Some(Hash::digest(&segment_seq.to_le_bytes()))
            },
            root: Hash::digest(b"audit-segment-root"),
            event_count: 1,
            start_ms,
            end_ms,
            audit_blob: if has_audit {
                Some(Hash::digest(b"audit-blob"))
            } else {
                None
            },
        },
    }
}

proptest! {
    #[test]
    fn checkpoint_policy_is_due_exact_and_monotonic(
        event_limit in 0u64..=10_000,
        interval_ms in 0u64..=60_000,
        event_count in 0u64..=10_000,
        elapsed_ms in 0u64..=60_000,
        extra_events in 0u64..=1_000,
        extra_ms in 0u64..=5_000,
    ) {
        let policy = CheckpointPolicy {
            event_limit,
            interval_ms,
        };
        let expected = event_count >= event_limit || elapsed_ms >= interval_ms;
        prop_assert_eq!(policy.is_due(event_count, elapsed_ms), expected);

        if expected {
            prop_assert!(policy.is_due(
                event_count.saturating_add(extra_events),
                elapsed_ms.saturating_add(extra_ms),
            ));
        }
    }

    #[test]
    fn valid_session_checkpoints_pass_and_report_observability(
        purpose in prop::string::string_regex("[a-zA-Z0-9 _.-]{1,64}").unwrap(),
        seeds in prop::collection::btree_set(1u8..=200u8, 1..=16),
        started_ms in 1u64..=1_000_000_000,
        start_offset in 0u64..=100_000,
        duration_ms in 0u64..=100_000,
        segment_seq in 0u64..=1_000,
        shared_mac in any::<bool>(),
        has_audit in any::<bool>(),
    ) {
        let seed_vec: Vec<u8> = seeds.into_iter().collect();
        let cp = valid_checkpoint(
            purpose,
            &seed_vec,
            started_ms,
            start_offset,
            duration_ms,
            segment_seq,
            shared_mac,
            has_audit,
        );

        prop_assert!(is_checkpoint_kind(CHECKPOINT_KIND));
        prop_assert!(check_session_checkpoint(CHECKPOINT_KIND, &cp).is_ok());
        prop_assert_eq!(cp.header.participant_count(), seed_vec.len());
        prop_assert_eq!(cp.segment.duration_ms(), duration_ms);
        prop_assert_eq!(cp.segment.has_audit_blob(), has_audit);
    }

    #[test]
    fn wrong_kind_and_broken_chain_links_are_rejected(
        bad_kind in "[a-z.]{1,24}".prop_filter("must differ from CHECKPOINT_KIND", |k| k != CHECKPOINT_KIND),
        nonzero_seq in 1u64..=500,
    ) {
        let mut cp0 = valid_checkpoint("collab".to_owned(), &[1, 2], 1_000, 0, 500, 0, false, false);

        prop_assert!(!is_checkpoint_kind(&bad_kind));
        prop_assert!(matches!(
            check_session_checkpoint(&bad_kind, &cp0),
            Err(CheckpointError::KindMismatch { ref kind }) if kind == &bad_kind
        ), "expected Err(CheckpointError::KindMismatch)");

        cp0.segment.prev_checkpoint = Some(Hash::digest(b"unexpected-prev"));
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &cp0),
            Err(CheckpointError::Field(_))
        ), "expected Err(CheckpointError::Field)");

        let mut cp_later = valid_checkpoint("collab".to_owned(), &[1, 2], 1_000, 0, 500, nonzero_seq, true, false);
        cp_later.segment.prev_checkpoint = None;
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &cp_later),
            Err(CheckpointError::Field(_))
        ), "expected Err(CheckpointError::Field)");
    }

    #[test]
    fn timestamp_participant_and_purpose_boundary_violations_are_rejected(
        started_ms in 10u64..=1_000_000,
        back_delta in 1u64..=10,
        dup_seed in 1u8..=200u8,
        extra_bytes in 1usize..=64,
    ) {
        let mut before_session = valid_checkpoint("collab".to_owned(), &[dup_seed], started_ms, 0, 100, 0, false, false);
        before_session.segment.start_ms = started_ms - back_delta;
        before_session.segment.end_ms = started_ms;
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &before_session),
            Err(CheckpointError::Field(_))
        ), "expected Err(CheckpointError::Field)");

        let mut inverted_segment = valid_checkpoint("collab".to_owned(), &[dup_seed], started_ms, 50, 100, 0, false, false);
        inverted_segment.segment.end_ms = inverted_segment.segment.start_ms - 1;
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &inverted_segment),
            Err(CheckpointError::Field(_))
        ), "expected Err(CheckpointError::Field)");

        let mut dup_participants = valid_checkpoint("collab".to_owned(), &[dup_seed], started_ms, 0, 100, 0, false, false);
        dup_participants.header.participants.push(participant_key(dup_seed));
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &dup_participants),
            Err(CheckpointError::Field(_))
        ), "expected Err(CheckpointError::Field)");

        let mut empty_participants = valid_checkpoint("collab".to_owned(), &[dup_seed], started_ms, 0, 100, 0, false, false);
        empty_participants.header.participants.clear();
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &empty_participants),
            Err(CheckpointError::Field(_))
        ), "expected Err(CheckpointError::Field)");

        let too_many: Vec<VerifyingKey> = (1u8..=(MAX_PARTICIPANTS as u8 + 1))
            .map(participant_key)
            .collect();
        let mut over_limit = valid_checkpoint("collab".to_owned(), &[dup_seed], started_ms, 0, 100, 0, false, false);
        over_limit.header.participants = too_many;
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &over_limit),
            Err(CheckpointError::Field(_))
        ), "expected Err(CheckpointError::Field)");

        let mut empty_purpose = valid_checkpoint(String::new(), &[dup_seed], started_ms, 0, 100, 0, false, false);
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &empty_purpose),
            Err(CheckpointError::Field(_))
        ), "expected Err(CheckpointError::Field)");
        empty_purpose.header.purpose = "p".repeat(MAX_PURPOSE_BYTES + extra_bytes);
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &empty_purpose),
            Err(CheckpointError::Field(_))
        ), "expected Err(CheckpointError::Field)");
    }
}
