//! Property-based audit suite for [`id_store::session_replay`]
//! (Gemini 22:49:01 id-store audit, 2027-01-02T15:46:46Z).
//!
//! Exercises permutation invariance, duplicate-event idempotence, gap
//! detection, equivocation/fork detection (distinct and identical event IDs),
//! predecessor link verification, per-field header immutability, signer
//! consistency, timestamp ordering boundaries, frame-count overflow
//! boundaries, and single-checkpoint validation propagation.

use id_store::session_checkpoint::{
    CheckpointError, MacScope, SegmentCheckpoint, SessionCheckpoint, SessionHeader,
};
use id_store::session_replay::{CheckpointEvent, ReplayError, replay_session};
use p2panda_core::{Hash, SigningKey, VerifyingKey};
use proptest::prelude::*;

fn verifying_key(seed: u8) -> VerifyingKey {
    SigningKey::from_bytes(&[seed; 32]).verifying_key()
}

fn tagged_hash(tag: &str, index: u64, salt: u64) -> Hash {
    let mut buf = Vec::with_capacity(tag.len().saturating_add(16));
    buf.extend_from_slice(tag.as_bytes());
    buf.extend_from_slice(&index.to_le_bytes());
    buf.extend_from_slice(&salt.to_le_bytes());
    Hash::digest(&buf)
}

fn make_header(salt: u64, started_ms: u64, shared_scope: bool) -> SessionHeader {
    let mac_scope = if shared_scope {
        MacScope::Shared
    } else {
        MacScope::PerParticipant
    };
    SessionHeader {
        session_id: tagged_hash("session", 0, salt),
        purpose: format!("audit-session-{salt}"),
        participants: vec![verifying_key(1), verifying_key(2)],
        started_ms,
        nonce: tagged_hash("nonce", 0, salt),
        mac_key_commitment: tagged_hash("mac", 0, salt),
        mac_scope,
    }
}

#[derive(Clone, Debug)]
struct SegmentSpec {
    gap_ms: u64,
    duration_ms: u64,
    event_count: u64,
    has_audit_blob: bool,
}

fn segment_spec_strategy() -> impl Strategy<Value = SegmentSpec> {
    (0_u64..=5_000, 0_u64..=5_000, 0_u64..=10_000, any::<bool>()).prop_map(
        |(gap_ms, duration_ms, event_count, has_audit_blob)| SegmentSpec {
            gap_ms,
            duration_ms,
            event_count,
            has_audit_blob,
        },
    )
}

fn build_valid_chain(
    salt: u64,
    started_ms: u64,
    shared_scope: bool,
    owner_seed: u8,
    specs: &[SegmentSpec],
) -> Vec<CheckpointEvent> {
    let header = make_header(salt, started_ms, shared_scope);
    let owner = verifying_key(owner_seed);
    let mut events = Vec::with_capacity(specs.len());
    let mut cursor_ms = started_ms;
    let mut prev_id: Option<Hash> = None;

    for (idx, spec) in specs.iter().enumerate() {
        let seq = u64::try_from(idx).unwrap_or(u64::MAX);
        let start_ms = cursor_ms.saturating_add(spec.gap_ms);
        let end_ms = start_ms.saturating_add(spec.duration_ms);
        let event_id = tagged_hash("event", seq, salt);
        let audit_blob = spec
            .has_audit_blob
            .then(|| tagged_hash("audit", seq, salt));

        events.push(CheckpointEvent {
            event_id,
            author: owner,
            checkpoint: SessionCheckpoint {
                header: header.clone(),
                segment: SegmentCheckpoint {
                    segment_seq: seq,
                    prev_checkpoint: prev_id,
                    root: tagged_hash("root", seq, salt),
                    event_count: spec.event_count,
                    start_ms,
                    end_ms,
                    audit_blob,
                },
            },
        });

        cursor_ms = end_ms;
        prev_id = Some(event_id);
    }

    events
}

fn deterministic_shuffle<T>(items: &mut [T], mut state: u64) {
    let len = items.len();
    for idx in (1..len).rev() {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let bound = u64::try_from(idx.saturating_add(1)).unwrap_or(1);
        let swap_idx = usize::try_from(state % bound).unwrap_or(0);
        items.swap(idx, swap_idx);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_permutation_invariance_and_exact_duplicate_idempotence(
        salt in any::<u64>(),
        started_ms in 0_u64..=1_000_000_000,
        shared_scope in any::<bool>(),
        owner_seed in 1_u8..=16,
        specs in prop::collection::vec(segment_spec_strategy(), 1..=16),
        shuffle_seed in any::<u64>(),
        dup_mask in any::<u16>(),
    ) {
        let canonical = build_valid_chain(salt, started_ms, shared_scope, owner_seed, &specs);
        let mut delivered = canonical.clone();
        for (idx, event) in canonical.iter().enumerate() {
            let bit = u32::try_from(idx).unwrap_or(0);
            if bit < 16 && (dup_mask & (1_u16 << bit)) != 0 {
                delivered.push(event.clone());
            }
        }
        deterministic_shuffle(&mut delivered, shuffle_seed);

        let result = replay_session(delivered);
        prop_assert!(result.is_ok(), "valid shuffled chain with duplicates must succeed");
        if let Ok(replay) = result {
            let expected_frames: u64 = specs.iter().map(|s| s.event_count).sum();
            let expected_blobs: Vec<Hash> = canonical
                .iter()
                .filter_map(|e| e.checkpoint.segment.audit_blob)
                .collect();
            let expected_segments = u64::try_from(canonical.len()).unwrap_or(0);

            prop_assert_eq!(replay.owner, verifying_key(owner_seed));
            prop_assert_eq!(replay.segments, expected_segments);
            prop_assert_eq!(replay.frames, expected_frames);
            prop_assert_eq!(replay.audit_blobs, expected_blobs);
            if let Some(first) = canonical.first() {
                prop_assert_eq!(replay.header, first.checkpoint.header.clone());
                prop_assert_eq!(replay.first_frame_ms, first.checkpoint.segment.start_ms);
            }
            if let Some(last) = canonical.last() {
                prop_assert_eq!(replay.last_frame_ms, last.checkpoint.segment.end_ms);
                prop_assert_eq!(replay.head, last.event_id);
            }
        }
    }

    #[test]
    fn prop_missing_segment_zero_reports_gap_at_zero(
        salt in any::<u64>(),
        started_ms in 0_u64..=1_000_000,
        specs in prop::collection::vec(segment_spec_strategy(), 2..=12),
        drop_raw in 1_usize..=11,
        shuffle_seed in any::<u64>(),
    ) {
        let canonical = build_valid_chain(salt, started_ms, false, 1, &specs);
        let drop_count = (drop_raw % (canonical.len() - 1)).max(1);
        let mut truncated: Vec<CheckpointEvent> = canonical.into_iter().skip(drop_count).collect();
        deterministic_shuffle(&mut truncated, shuffle_seed);

        let expected_found = u64::try_from(drop_count).unwrap_or(0);
        prop_assert_eq!(
            replay_session(truncated),
            Err(ReplayError::Gap {
                expected: 0,
                found: expected_found,
            })
        );
    }

    #[test]
    fn prop_mid_chain_gap_names_first_missing_segment(
        salt in any::<u64>(),
        started_ms in 0_u64..=1_000_000,
        specs in prop::collection::vec(segment_spec_strategy(), 3..=12),
        gap_raw in 0_usize..=10,
        shuffle_seed in any::<u64>(),
    ) {
        let mut events = build_valid_chain(salt, started_ms, true, 2, &specs);
        let gap_idx = 1 + (gap_raw % (events.len() - 2));
        events.remove(gap_idx);
        deterministic_shuffle(&mut events, shuffle_seed);

        let gap_seq = u64::try_from(gap_idx).unwrap_or(0);
        prop_assert_eq!(
            replay_session(events),
            Err(ReplayError::Gap {
                expected: gap_seq,
                found: gap_seq.saturating_add(1),
            })
        );
    }

    #[test]
    fn prop_fork_distinct_and_same_event_id_rejected(
        salt in any::<u64>(),
        started_ms in 0_u64..=1_000_000,
        specs in prop::collection::vec(segment_spec_strategy(), 1..=10),
        target_raw in 0_usize..=9,
        reuse_same_id in any::<bool>(),
    ) {
        let mut events = build_valid_chain(salt, started_ms, false, 3, &specs);
        let target_idx = target_raw % events.len();
        let target_seq = u64::try_from(target_idx).unwrap_or(0);

        if let Some(original) = events.get(target_idx).cloned() {
            let mut fork_event = original.clone();
            fork_event.checkpoint.segment.root = tagged_hash("fork-root", target_seq, salt.wrapping_add(1));
            if !reuse_same_id {
                fork_event.event_id = tagged_hash("fork-event", target_seq, salt.wrapping_add(1));
            }
            let expected_first = original.event_id;
            let expected_second = fork_event.event_id;
            events.push(fork_event);

            prop_assert_eq!(
                replay_session(events),
                Err(ReplayError::Fork {
                    segment_seq: target_seq,
                    first: expected_first,
                    second: expected_second,
                })
            );
        }
    }

    #[test]
    fn prop_broken_link_on_any_nonzero_segment_rejected(
        salt in any::<u64>(),
        started_ms in 0_u64..=1_000_000,
        specs in prop::collection::vec(segment_spec_strategy(), 2..=12),
        target_raw in 0_usize..=10,
        shuffle_seed in any::<u64>(),
    ) {
        let mut events = build_valid_chain(salt, started_ms, true, 4, &specs);
        let target_idx = 1 + (target_raw % (events.len() - 1));
        let broken_id = events.get(target_idx).map(|e| e.event_id);

        if let Some(target) = events.get_mut(target_idx) {
            target.checkpoint.segment.prev_checkpoint =
                Some(tagged_hash("wrong-prev", u64::try_from(target_idx).unwrap_or(0), salt.wrapping_add(7)));
        }
        deterministic_shuffle(&mut events, shuffle_seed);

        if let Some(event_id) = broken_id {
            prop_assert_eq!(
                replay_session(events),
                Err(ReplayError::BrokenLink { event_id })
            );
        }
    }

    #[test]
    fn prop_header_mutation_on_any_field_rejected(
        salt in any::<u64>(),
        started_ms in 10_u64..=1_000_000,
        specs in prop::collection::vec(segment_spec_strategy(), 2..=10),
        target_raw in 0_usize..=8,
        field_selector in 0_u8..=6,
        shuffle_seed in any::<u64>(),
    ) {
        let mut events = build_valid_chain(salt, started_ms, false, 5, &specs);
        let target_idx = 1 + (target_raw % (events.len() - 1));
        let mutated_id = events.get(target_idx).map(|e| e.event_id);

        if let Some(target) = events.get_mut(target_idx) {
            let hdr = &mut target.checkpoint.header;
            match field_selector {
                0 => hdr.session_id = tagged_hash("other-session", 1, salt.wrapping_add(9)),
                1 => hdr.purpose = format!("mutated-purpose-{salt}"),
                2 => hdr.participants.push(verifying_key(99)),
                3 => hdr.started_ms = started_ms.saturating_sub(1),
                4 => hdr.nonce = tagged_hash("other-nonce", 1, salt.wrapping_add(9)),
                5 => hdr.mac_key_commitment = tagged_hash("other-mac", 1, salt.wrapping_add(9)),
                _ => {
                    hdr.mac_scope = match hdr.mac_scope {
                        MacScope::Shared => MacScope::PerParticipant,
                        MacScope::PerParticipant => MacScope::Shared,
                    };
                }
            }
        }
        deterministic_shuffle(&mut events, shuffle_seed);

        if let Some(event_id) = mutated_id {
            prop_assert_eq!(
                replay_session(events),
                Err(ReplayError::HeaderChanged { event_id })
            );
        }
    }

    #[test]
    fn prop_signer_change_on_any_nonzero_segment_rejected(
        salt in any::<u64>(),
        started_ms in 0_u64..=1_000_000,
        specs in prop::collection::vec(segment_spec_strategy(), 2..=10),
        target_raw in 0_usize..=8,
        shuffle_seed in any::<u64>(),
    ) {
        let mut events = build_valid_chain(salt, started_ms, false, 6, &specs);
        let target_idx = 1 + (target_raw % (events.len() - 1));
        let foreign_id = events.get(target_idx).map(|e| e.event_id);

        if let Some(target) = events.get_mut(target_idx) {
            target.author = verifying_key(42);
        }
        deterministic_shuffle(&mut events, shuffle_seed);

        if let Some(event_id) = foreign_id {
            prop_assert_eq!(
                replay_session(events),
                Err(ReplayError::SignerChanged { event_id })
            );
        }
    }

    #[test]
    fn prop_overlapping_segment_rejected_and_touching_boundary_accepted(
        salt in any::<u64>(),
        started_ms in 0_u64..=1_000_000,
        first_dur in 1_u64..=10_000,
        second_dur in 0_u64..=10_000,
        overlap in 1_u64..=10_000,
    ) {
        let specs = vec![
            SegmentSpec {
                gap_ms: 0,
                duration_ms: first_dur,
                event_count: 10,
                has_audit_blob: false,
            },
            SegmentSpec {
                gap_ms: 0,
                duration_ms: second_dur,
                event_count: 20,
                has_audit_blob: true,
            },
        ];
        let touching = build_valid_chain(salt, started_ms, true, 7, &specs);
        prop_assert!(
            replay_session(touching.clone()).is_ok(),
            "adjacent segment starting at prev.end_ms must be accepted"
        );

        let mut overlapping = touching;
        let prev_end = started_ms.saturating_add(first_dur);
        let step_back = overlap.min(first_dur);
        let early_start = prev_end.saturating_sub(step_back);
        let second_id = overlapping.get(1).map(|e| e.event_id);

        if let Some(second) = overlapping.get_mut(1) {
            second.checkpoint.segment.start_ms = early_start;
            second.checkpoint.segment.end_ms = early_start.saturating_add(second_dur);
        }

        if let Some(event_id) = second_id {
            prop_assert_eq!(
                replay_session(overlapping),
                Err(ReplayError::OutOfOrder { event_id })
            );
        }
    }

    #[test]
    fn prop_frame_count_overflow_boundary(
        salt in any::<u64>(),
        started_ms in 0_u64..=1_000_000,
        first_frames in 1_u64..=(u64::MAX - 1),
    ) {
        let exact_second = u64::MAX - first_frames;
        let exact_specs = vec![
            SegmentSpec {
                gap_ms: 0,
                duration_ms: 10,
                event_count: first_frames,
                has_audit_blob: false,
            },
            SegmentSpec {
                gap_ms: 0,
                duration_ms: 10,
                event_count: exact_second,
                has_audit_blob: false,
            },
        ];
        let exact_chain = build_valid_chain(salt, started_ms, false, 8, &exact_specs);
        let exact_res = replay_session(exact_chain);
        prop_assert!(exact_res.is_ok(), "sum == u64::MAX must not overflow");
        if let Ok(replay) = exact_res {
            prop_assert_eq!(replay.frames, u64::MAX);
        }

        let overflow_specs = vec![
            SegmentSpec {
                gap_ms: 0,
                duration_ms: 10,
                event_count: first_frames,
                has_audit_blob: false,
            },
            SegmentSpec {
                gap_ms: 0,
                duration_ms: 10,
                event_count: exact_second.saturating_add(1),
                has_audit_blob: false,
            },
        ];
        let overflow_chain = build_valid_chain(salt, started_ms, false, 8, &overflow_specs);
        prop_assert_eq!(
            replay_session(overflow_chain),
            Err(ReplayError::FrameCountOverflow)
        );
    }

    #[test]
    fn prop_invalid_single_checkpoint_propagates_invalid_error(
        salt in any::<u64>(),
        started_ms in 10_u64..=1_000_000,
        specs in prop::collection::vec(segment_spec_strategy(), 2..=8),
        violation in 0_u8..=3,
    ) {
        let mut events = build_valid_chain(salt, started_ms, true, 9, &specs);
        let corrupted_id = match violation {
            0 => {
                if let Some(ev) = events.get_mut(0) {
                    ev.checkpoint.header.purpose.clear();
                }
                events.first().map(|e| e.event_id)
            }
            1 => {
                if let Some(ev) = events.get_mut(0) {
                    ev.checkpoint.segment.prev_checkpoint = Some(tagged_hash("stray", 0, salt));
                }
                events.first().map(|e| e.event_id)
            }
            2 => {
                if let Some(ev) = events.get_mut(1) {
                    ev.checkpoint.segment.prev_checkpoint = None;
                }
                events.get(1).map(|e| e.event_id)
            }
            _ => {
                if let Some(ev) = events.get_mut(1) {
                    ev.checkpoint.segment.start_ms = ev.checkpoint.segment.end_ms.saturating_add(1);
                }
                events.get(1).map(|e| e.event_id)
            }
        };
        let res = replay_session(events);
        match (res, corrupted_id) {
            (
                Err(ReplayError::Invalid {
                    event_id,
                    error: CheckpointError::Field(_),
                }),
                Some(expected_id),
            ) => prop_assert_eq!(event_id, expected_id),
            (other, _) => prop_assert!(false, "expected ReplayError::Invalid(Field), got {other:?}"),
        }
    }
}

#[test]
fn empty_input_returns_empty_error() {
    assert_eq!(replay_session(Vec::new()), Err(ReplayError::Empty));
    assert_eq!(replay_session(std::iter::empty()), Err(ReplayError::Empty));
}
