#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit suite for `id_store::session_replay`.
//!
//! Verifies permutation/duplicate invariance, gap detection, fork detection,
//! broken-link rejection, timestamp monotonicity, header/signer immutability,
//! and frame-count overflow protection across randomized checkpoint chains.

use id_store::session_checkpoint::{MacScope, SegmentCheckpoint, SessionCheckpoint, SessionHeader};
use id_store::session_replay::{CheckpointEvent, ReplayError, replay_session};
use p2panda_core::{Hash, SigningKey, VerifyingKey};
use proptest::prelude::*;

fn test_key(seed: u8) -> VerifyingKey {
    SigningKey::from_bytes(&[seed; 32]).verifying_key()
}

fn test_header(purpose: &str, started_ms: u64) -> SessionHeader {
    SessionHeader {
        session_id: Hash::digest(b"audit-220001-session"),
        purpose: purpose.to_owned(),
        participants: vec![test_key(1), test_key(2)],
        started_ms,
        nonce: Hash::digest(b"audit-220001-nonce"),
        mac_key_commitment: Hash::digest(b"audit-220001-mac-key"),
        mac_scope: MacScope::PerParticipant,
    }
}

fn event_id(seq: u64) -> Hash {
    Hash::digest(format!("audit-220001-checkpoint-{seq}").as_bytes())
}

#[derive(Clone, Debug)]
struct SegmentSpec {
    event_count: u64,
    gap_ms: u64,
    duration_ms: u64,
    has_audit_blob: bool,
}

fn arb_segment_spec() -> impl Strategy<Value = SegmentSpec> {
    (1u64..=5_000, 0u64..=10_000, 0u64..=10_000, any::<bool>()).prop_map(
        |(event_count, gap_ms, duration_ms, has_audit_blob)| SegmentSpec {
            event_count,
            gap_ms,
            duration_ms,
            has_audit_blob,
        },
    )
}

fn build_valid_chain(specs: &[SegmentSpec], started_ms: u64) -> Vec<CheckpointEvent> {
    let header = test_header("audit-session-replay", started_ms);
    let owner = test_key(1);
    let mut cursor_ms = started_ms;
    let mut events = Vec::with_capacity(specs.len());

    for (idx, spec) in specs.iter().enumerate() {
        let seq = u64::try_from(idx).unwrap();
        let start_ms = if idx == 0 {
            cursor_ms
        } else {
            cursor_ms.saturating_add(spec.gap_ms)
        };
        let end_ms = start_ms.saturating_add(spec.duration_ms);
        cursor_ms = end_ms;

        events.push(CheckpointEvent {
            event_id: event_id(seq),
            author: owner,
            checkpoint: SessionCheckpoint {
                header: header.clone(),
                segment: SegmentCheckpoint {
                    segment_seq: seq,
                    prev_checkpoint: seq.checked_sub(1).map(event_id),
                    root: Hash::digest(format!("audit-root-{seq}").as_bytes()),
                    event_count: spec.event_count,
                    start_ms,
                    end_ms,
                    audit_blob: spec
                        .has_audit_blob
                        .then(|| Hash::digest(format!("audit-blob-{seq}").as_bytes())),
                },
            },
        });
    }

    events
}

fn permute_with_duplicates(
    chain: &[CheckpointEvent],
    shuffle_seed: u64,
    dup_indices: &[usize],
) -> Vec<CheckpointEvent> {
    let mut out = chain.to_vec();
    for &idx in dup_indices {
        if !chain.is_empty() {
            out.push(chain[idx % chain.len()].clone());
        }
    }
    let mut state = shuffle_seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    for i in (1..out.len()).rev() {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        let j = usize::try_from(state % u64::try_from(i + 1).unwrap()).unwrap();
        out.swap(i, j);
    }
    out
}

proptest! {
    #[test]
    fn prop_valid_chain_permutation_and_duplicate_invariance(
        specs in prop::collection::vec(arb_segment_spec(), 1..=10),
        started_ms in 1u64..=1_000_000,
        shuffle_seed in any::<u64>(),
        dup_indices in prop::collection::vec(0usize..16, 0..=6),
    ) {
        let canonical = build_valid_chain(&specs, started_ms);
        let shuffled = permute_with_duplicates(&canonical, shuffle_seed, &dup_indices);

        let replay_canon = replay_session(canonical.clone()).unwrap();
        let replay_shuf = replay_session(shuffled).unwrap();

        prop_assert_eq!(&replay_canon, &replay_shuf);
        prop_assert_eq!(replay_canon.segments, u64::try_from(specs.len()).unwrap());
        let expected_frames: u64 = specs.iter().map(|s| s.event_count).sum();
        prop_assert_eq!(replay_canon.frames, expected_frames);
        prop_assert_eq!(replay_canon.first_frame_ms, canonical[0].checkpoint.segment.start_ms);
        prop_assert_eq!(
            replay_canon.last_frame_ms,
            canonical.last().unwrap().checkpoint.segment.end_ms
        );
        prop_assert_eq!(replay_canon.head, canonical.last().unwrap().event_id);

        let expected_blobs: Vec<Hash> = canonical
            .iter()
            .filter_map(|e| e.checkpoint.segment.audit_blob)
            .collect();
        prop_assert_eq!(replay_canon.audit_blobs, expected_blobs);
    }

    #[test]
    fn prop_missing_segment_reports_first_gap(
        specs in prop::collection::vec(arb_segment_spec(), 2..=8),
        drop_raw in 0usize..8,
        shuffle_seed in any::<u64>(),
    ) {
        let mut chain = build_valid_chain(&specs, 1_000);
        let drop_idx = drop_raw % (chain.len() - 1);
        chain.remove(drop_idx);
        let shuffled = permute_with_duplicates(&chain, shuffle_seed, &[]);

        let expected_seq = u64::try_from(drop_idx).unwrap();
        prop_assert_eq!(
            replay_session(shuffled),
            Err(ReplayError::Gap {
                expected: expected_seq,
                found: expected_seq + 1,
            })
        );
    }

    #[test]
    fn prop_equivocation_at_any_segment_reports_fork(
        specs in prop::collection::vec(arb_segment_spec(), 1..=8),
        fork_raw in 0usize..8,
        shuffle_seed in any::<u64>(),
    ) {
        let mut chain = build_valid_chain(&specs, 1_000);
        let fork_idx = fork_raw % chain.len();
        let mut conflicting = chain[fork_idx].clone();
        conflicting.event_id = Hash::digest(format!("fork-event-{fork_idx}").as_bytes());
        conflicting.checkpoint.segment.root = Hash::digest(format!("fork-root-{fork_idx}").as_bytes());
        chain.push(conflicting);

        let shuffled = permute_with_duplicates(&chain, shuffle_seed, &[]);
        let err = replay_session(shuffled).unwrap_err();
        let expected_seq = u64::try_from(fork_idx).unwrap();
        prop_assert!(
            matches!(err, ReplayError::Fork { segment_seq, .. } if segment_seq == expected_seq),
            "expected Fork at segment {expected_seq}, got {err:?}"
        );
    }

    #[test]
    fn prop_broken_prev_link_or_time_regression_rejected(
        specs in prop::collection::vec(arb_segment_spec(), 2..=8),
        target_raw in 1usize..8,
        test_time_regression in any::<bool>(),
    ) {
        let mut chain = build_valid_chain(&specs, 50_000);
        let idx = 1 + (target_raw % (chain.len() - 1));
        let target_id = chain[idx].event_id;

        if test_time_regression {
            let prev_end = chain[idx - 1].checkpoint.segment.end_ms;
            let earlier = prev_end - 1;
            chain[idx].checkpoint.segment.start_ms = earlier;
            chain[idx].checkpoint.segment.end_ms = earlier;
            prop_assert_eq!(
                replay_session(chain),
                Err(ReplayError::OutOfOrder { event_id: target_id })
            );
        } else {
            chain[idx].checkpoint.segment.prev_checkpoint =
                Some(Hash::digest(b"broken-prev-checkpoint"));
            prop_assert_eq!(
                replay_session(chain),
                Err(ReplayError::BrokenLink { event_id: target_id })
            );
        }
    }

    #[test]
    fn prop_header_or_signer_mutation_rejected(
        specs in prop::collection::vec(arb_segment_spec(), 2..=8),
        target_raw in 1usize..8,
        mutate_signer in any::<bool>(),
    ) {
        let mut chain = build_valid_chain(&specs, 1_000);
        let idx = 1 + (target_raw % (chain.len() - 1));
        let target_id = chain[idx].event_id;

        if mutate_signer {
            chain[idx].author = test_key(9);
            prop_assert_eq!(
                replay_session(chain),
                Err(ReplayError::SignerChanged { event_id: target_id })
            );
        } else {
            chain[idx].checkpoint.header.purpose = "mutated-purpose".to_owned();
            prop_assert_eq!(
                replay_session(chain),
                Err(ReplayError::HeaderChanged { event_id: target_id })
            );
        }
    }

    #[test]
    fn prop_frame_count_overflow_rejected(
        slack in 0u64..=10_000,
        excess in 1u64..=10_000,
    ) {
        let specs = vec![
            SegmentSpec {
                event_count: u64::MAX - slack,
                gap_ms: 0,
                duration_ms: 10,
                has_audit_blob: false,
            },
            SegmentSpec {
                event_count: slack.saturating_add(excess),
                gap_ms: 0,
                duration_ms: 10,
                has_audit_blob: false,
            },
        ];
        let chain = build_valid_chain(&specs, 1_000);
        prop_assert_eq!(replay_session(chain), Err(ReplayError::FrameCountOverflow));
    }
}
