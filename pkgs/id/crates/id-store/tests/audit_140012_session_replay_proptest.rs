//! Property-based permutation-invariance, duplicate-idempotence, gap, fork,
//! broken-link, header/signer-tamper, out-of-order, and frame-overflow tests
//! for `id_store::session_replay::replay_session` (Refs #2036, #22304, #4405, #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use p2panda_core::{Hash, SigningKey, VerifyingKey};
use proptest::prelude::*;

use id_store::session_checkpoint::{MacScope, SegmentCheckpoint, SessionCheckpoint, SessionHeader};
use id_store::session_replay::{CheckpointEvent, ReplayError, replay_session};

fn vk(seed: u8) -> VerifyingKey {
    SigningKey::from_bytes(&[seed; 32]).verifying_key()
}

fn make_header(owner_seed: u8, peer_seed: u8, purpose: &str) -> SessionHeader {
    SessionHeader {
        session_id: Hash::digest(format!("session:{owner_seed}:{peer_seed}:{purpose}").as_bytes()),
        purpose: purpose.to_owned(),
        participants: vec![vk(owner_seed), vk(peer_seed)],
        started_ms: 1_000,
        nonce: Hash::digest(b"replay-proptest-nonce"),
        mac_key_commitment: Hash::digest(b"replay-proptest-mac"),
        mac_scope: MacScope::PerParticipant,
    }
}

#[derive(Clone, Debug)]
struct SegSpec {
    event_count: u64,
    gap_ms: u64,
    duration_ms: u64,
    has_audit_blob: bool,
}

fn seg_spec_strategy() -> impl Strategy<Value = SegSpec> {
    (1u64..=10_000, 0u64..=5_000, 0u64..=5_000, any::<bool>()).prop_map(
        |(event_count, gap_ms, duration_ms, has_audit_blob)| SegSpec {
            event_count,
            gap_ms,
            duration_ms,
            has_audit_blob,
        },
    )
}

fn build_chain(
    header: &SessionHeader,
    owner: VerifyingKey,
    specs: &[SegSpec],
) -> Vec<CheckpointEvent> {
    let mut chain = Vec::with_capacity(specs.len());
    let mut prev_id: Option<Hash> = None;
    let mut cursor_ms: u64 = header.started_ms;
    for (idx, spec) in specs.iter().enumerate() {
        let seq = u64::try_from(idx).unwrap();
        let start_ms = cursor_ms + spec.gap_ms;
        let end_ms = start_ms + spec.duration_ms;
        let event_id = Hash::digest(format!("evt:{seq}:{start_ms}:{end_ms}").as_bytes());
        let audit_blob = spec
            .has_audit_blob
            .then(|| Hash::digest(format!("audit:{seq}").as_bytes()));
        chain.push(CheckpointEvent {
            event_id,
            author: owner,
            checkpoint: SessionCheckpoint {
                header: header.clone(),
                segment: SegmentCheckpoint {
                    segment_seq: seq,
                    prev_checkpoint: prev_id,
                    root: Hash::digest(format!("root:{seq}").as_bytes()),
                    event_count: spec.event_count,
                    start_ms,
                    end_ms,
                    audit_blob,
                },
            },
        });
        prev_id = Some(event_id);
        cursor_ms = end_ms;
    }
    chain
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn valid_chain_is_permutation_invariant_and_duplicate_idempotent(
        specs in proptest::collection::vec(seg_spec_strategy(), 1..=10),
        perm_keys in proptest::collection::vec(any::<u64>(), 10),
        dup_mask in proptest::collection::vec(any::<bool>(), 10),
    ) {
        let header = make_header(1, 2, "proptest-session");
        let owner = vk(1);
        let chain = build_chain(&header, owner, &specs);
        let canonical = replay_session(chain.clone()).unwrap();

        let expected_frames: u64 = specs.iter().map(|s| s.event_count).sum();
        let expected_blobs: Vec<Hash> = chain
            .iter()
            .filter_map(|e| e.checkpoint.segment.audit_blob)
            .collect();
        prop_assert_eq!(canonical.segments, u64::try_from(specs.len()).unwrap());
        prop_assert_eq!(canonical.frames, expected_frames);
        prop_assert_eq!(canonical.owner, owner);
        prop_assert_eq!(canonical.head, chain.last().unwrap().event_id);
        prop_assert_eq!(canonical.first_frame_ms, chain[0].checkpoint.segment.start_ms);
        prop_assert_eq!(canonical.last_frame_ms, chain.last().unwrap().checkpoint.segment.end_ms);
        prop_assert_eq!(&canonical.audit_blobs, &expected_blobs);

        // Build a permuted + duplicated copy of the chain.
        let mut indexed: Vec<(u64, CheckpointEvent)> = chain
            .iter()
            .enumerate()
            .map(|(i, ev)| (perm_keys[i % perm_keys.len()], ev.clone()))
            .collect();
        for (i, ev) in chain.iter().enumerate() {
            if dup_mask[i % dup_mask.len()] {
                indexed.push((perm_keys[i % perm_keys.len()].wrapping_add(1), ev.clone()));
            }
        }
        indexed.sort_by_key(|(k, _)| *k);
        let shuffled: Vec<CheckpointEvent> = indexed.into_iter().map(|(_, ev)| ev).collect();

        let replayed = replay_session(shuffled).unwrap();
        prop_assert_eq!(replayed, canonical);
    }

    #[test]
    fn deleting_any_non_terminal_segment_reports_exact_gap(
        specs in proptest::collection::vec(seg_spec_strategy(), 2..=8),
        drop_raw in any::<usize>(),
    ) {
        let header = make_header(1, 2, "gap-test");
        let mut chain = build_chain(&header, vk(1), &specs);
        let drop_idx = drop_raw % (chain.len() - 1);
        chain.remove(drop_idx);

        let expected = u64::try_from(drop_idx).unwrap();
        let found = expected + 1;
        prop_assert_eq!(
            replay_session(chain),
            Err(ReplayError::Gap { expected, found })
        );
    }

    #[test]
    fn equivocating_any_segment_reports_fork(
        specs in proptest::collection::vec(seg_spec_strategy(), 1..=8),
        fork_raw in any::<usize>(),
    ) {
        let header = make_header(1, 2, "fork-test");
        let mut chain = build_chain(&header, vk(1), &specs);
        let fork_idx = fork_raw % chain.len();
        let mut rival = chain[fork_idx].clone();
        rival.event_id = Hash::digest(b"rival-event-id");
        rival.checkpoint.segment.root = Hash::digest(b"rival-root");
        chain.push(rival);

        let expected_seq = u64::try_from(fork_idx).unwrap();
        let err = replay_session(chain).unwrap_err();
        prop_assert!(matches!(err, ReplayError::Fork { segment_seq, .. } if segment_seq == expected_seq), "expected Fork at the expected segment");
    }

    #[test]
    fn tampering_with_link_header_signer_or_time_is_rejected(
        specs in proptest::collection::vec(seg_spec_strategy(), 2..=6),
        target_raw in any::<usize>(),
    ) {
        let header = make_header(1, 2, "tamper-test");
        let chain = build_chain(&header, vk(1), &specs);
        let idx = 1 + (target_raw % (chain.len() - 1));
        let target_id = chain[idx].event_id;

        // 1. BrokenLink
        let mut broken = chain.clone();
        broken[idx].checkpoint.segment.prev_checkpoint = Some(Hash::digest(b"wrong-prev"));
        prop_assert_eq!(
            replay_session(broken),
            Err(ReplayError::BrokenLink { event_id: target_id })
        );

        // 2. HeaderChanged
        let mut bad_hdr = chain.clone();
        bad_hdr[idx].checkpoint.header.purpose = "tampered-purpose".to_owned();
        prop_assert_eq!(
            replay_session(bad_hdr),
            Err(ReplayError::HeaderChanged { event_id: target_id })
        );

        // 3. SignerChanged
        let mut bad_signer = chain.clone();
        bad_signer[idx].author = vk(9);
        prop_assert_eq!(
            replay_session(bad_signer),
            Err(ReplayError::SignerChanged { event_id: target_id })
        );

        // 4. OutOfOrder (requires previous end_ms > 0)
        let prev_end = chain[idx - 1].checkpoint.segment.end_ms;
        if prev_end > 0 {
            let mut early = chain;
            early[idx].checkpoint.segment.start_ms = prev_end - 1;
            if early[idx].checkpoint.segment.end_ms < early[idx].checkpoint.segment.start_ms {
                early[idx].checkpoint.segment.end_ms = early[idx].checkpoint.segment.start_ms;
            }
            prop_assert_eq!(
                replay_session(early),
                Err(ReplayError::OutOfOrder { event_id: target_id })
            );
        }
    }

    #[test]
    fn frame_count_overflow_is_rejected_cleanly(
        extra in 1u64..=10_000,
    ) {
        let header = make_header(1, 2, "overflow-test");
        let specs = vec![
            SegSpec {
                event_count: u64::MAX,
                gap_ms: 0,
                duration_ms: 10,
                has_audit_blob: false,
            },
            SegSpec {
                event_count: extra,
                gap_ms: 0,
                duration_ms: 10,
                has_audit_blob: false,
            },
        ];
        let chain = build_chain(&header, vk(1), &specs);
        prop_assert_eq!(replay_session(chain), Err(ReplayError::FrameCountOverflow));
    }
}
