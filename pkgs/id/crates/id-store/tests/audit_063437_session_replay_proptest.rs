#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
//! Property-based audit suite for `id_store::session_replay`
//! (run `063437`, Refs #4405, #20785).
//!
//! Covers:
//! - Permutation and duplicate-delivery invariance across valid multi-segment chains.
//! - Exact `ReplayError::Gap { expected, found }` reporting when any segment is omitted.
//! - Exact `ReplayError::Fork { segment_seq, .. }` detection when any segment equivocates.
//! - Fail-closed detection of `BrokenLink`, `SignerChanged`, `HeaderChanged`, and `OutOfOrder`.

use id_store::session_checkpoint::{MacScope, SegmentCheckpoint, SessionCheckpoint, SessionHeader};
use id_store::session_replay::{CheckpointEvent, ReplayError, replay_session};
use p2panda_core::{Hash, SigningKey, VerifyingKey};
use proptest::prelude::*;

fn vk(seed: u8) -> VerifyingKey {
    SigningKey::from_bytes(&[seed; 32]).verifying_key()
}

fn make_header(session_tag: u8, purpose: &str) -> SessionHeader {
    SessionHeader {
        session_id: Hash::digest([session_tag, 1]),
        purpose: purpose.to_owned(),
        participants: vec![vk(1), vk(2)],
        started_ms: 1_000,
        nonce: Hash::digest([session_tag, 2]),
        mac_key_commitment: Hash::digest([session_tag, 3]),
        mac_scope: MacScope::PerParticipant,
    }
}

fn build_chain(specs: &[(u64, u64, u64, bool)], session_tag: u8) -> Vec<CheckpointEvent> {
    let header = make_header(session_tag, "audit-session");
    let owner = vk(1);
    let mut out = Vec::with_capacity(specs.len());
    let mut prev_id: Option<Hash> = None;
    let mut cursor_ms: u64 = 1_000;

    for (i, &(frames, gap_ms, dur_ms, has_audit)) in specs.iter().enumerate() {
        let seq = u64::try_from(i).unwrap();
        let start_ms = cursor_ms.saturating_add(gap_ms);
        let end_ms = start_ms.saturating_add(dur_ms);
        cursor_ms = end_ms;

        let event_id = Hash::digest(format!("evt-{session_tag}-{seq}").as_bytes());
        let audit_blob =
            has_audit.then(|| Hash::digest(format!("audit-{session_tag}-{seq}").as_bytes()));

        out.push(CheckpointEvent {
            event_id,
            author: owner,
            checkpoint: SessionCheckpoint {
                header: header.clone(),
                segment: SegmentCheckpoint {
                    segment_seq: seq,
                    prev_checkpoint: prev_id,
                    root: Hash::digest(format!("root-{session_tag}-{seq}").as_bytes()),
                    event_count: frames,
                    start_ms,
                    end_ms,
                    audit_blob,
                },
            },
        });
        prev_id = Some(event_id);
    }
    out
}

fn shuffle_events(events: &[CheckpointEvent], seed: u64) -> Vec<CheckpointEvent> {
    let mut out = events.to_vec();
    let mut state = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    for i in (1..out.len()).rev() {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        let j = usize::try_from(state % u64::try_from(i + 1).unwrap()).unwrap();
        out.swap(i, j);
    }
    out
}

fn arb_seg_spec() -> impl Strategy<Value = (u64, u64, u64, bool)> {
    (1u64..=500u64, 0u64..=500u64, 0u64..=500u64, any::<bool>())
}

proptest! {
    #[test]
    fn prop_valid_chain_permutation_and_duplicate_invariance(
        specs in prop::collection::vec(arb_seg_spec(), 1..=8),
        shuffle_seed in any::<u64>(),
        dup_idx in any::<usize>(),
    ) {
        let chain = build_chain(&specs, 7);
        let expected_frames: u64 = specs.iter().map(|s| s.0).sum();
        let expected_audits: Vec<Hash> = chain
            .iter()
            .filter_map(|e| e.checkpoint.segment.audit_blob)
            .collect();

        let mut shuffled = shuffle_events(&chain, shuffle_seed);
        let dup_event = chain[dup_idx % chain.len()].clone();
        shuffled.push(dup_event);

        let replay = replay_session(shuffled).unwrap();
        prop_assert_eq!(replay.segments, u64::try_from(chain.len()).unwrap());
        prop_assert_eq!(replay.frames, expected_frames);
        prop_assert_eq!(replay.first_frame_ms, chain.first().unwrap().checkpoint.segment.start_ms);
        prop_assert_eq!(replay.last_frame_ms, chain.last().unwrap().checkpoint.segment.end_ms);
        prop_assert_eq!(replay.head, chain.last().unwrap().event_id);
        prop_assert_eq!(replay.owner, vk(1));
        prop_assert_eq!(replay.audit_blobs, expected_audits);
    }

    #[test]
    fn prop_omitting_any_non_tail_segment_reports_exact_gap(
        specs in prop::collection::vec(arb_seg_spec(), 2..=7),
        omit_raw in any::<usize>(),
    ) {
        let mut chain = build_chain(&specs, 11);
        let omit_idx = omit_raw % (chain.len() - 1);
        chain.remove(omit_idx);
        let expected = u64::try_from(omit_idx).unwrap();
        let found = expected + 1;
        prop_assert_eq!(
            replay_session(chain),
            Err(ReplayError::Gap { expected, found })
        );
    }

    #[test]
    fn prop_equivocation_at_any_segment_reports_fork(
        specs in prop::collection::vec(arb_seg_spec(), 1..=6),
        fork_raw in any::<usize>(),
    ) {
        let mut chain = build_chain(&specs, 13);
        let fork_idx = fork_raw % chain.len();
        let mut equiv = chain[fork_idx].clone();
        equiv.event_id = Hash::digest(b"forked-event-id");
        equiv.checkpoint.segment.root = Hash::digest(b"forked-root");
        chain.push(equiv);

        let err = replay_session(chain).unwrap_err();
        let expected_seq = u64::try_from(fork_idx).unwrap();
        let matched =
            matches!(err, ReplayError::Fork { segment_seq, .. } if segment_seq == expected_seq);
        prop_assert!(matched);
    }

    #[test]
    fn prop_broken_link_signer_header_and_out_of_order_rejections(
        specs in prop::collection::vec((1u64..=200u64, 0u64..=100u64, 10u64..=200u64, any::<bool>()), 2..=6),
        target_raw in any::<usize>(),
    ) {
        let base_chain = build_chain(&specs, 19);
        let idx = 1 + (target_raw % (base_chain.len() - 1));
        let target_id = base_chain[idx].event_id;

        // 1. BrokenLink
        let mut broken = base_chain.clone();
        broken[idx].checkpoint.segment.prev_checkpoint = Some(Hash::digest(b"wrong-prev"));
        prop_assert_eq!(
            replay_session(broken),
            Err(ReplayError::BrokenLink { event_id: target_id })
        );

        // 2. SignerChanged
        let mut wrong_signer = base_chain.clone();
        wrong_signer[idx].author = vk(2);
        prop_assert_eq!(
            replay_session(wrong_signer),
            Err(ReplayError::SignerChanged { event_id: target_id })
        );

        // 3. HeaderChanged
        let mut wrong_header = base_chain.clone();
        wrong_header[idx].checkpoint.header.purpose = "tampered-purpose".to_owned();
        prop_assert_eq!(
            replay_session(wrong_header),
            Err(ReplayError::HeaderChanged { event_id: target_id })
        );

        // 4. OutOfOrder (start_ms strictly before previous end_ms, while start_ms <= end_ms)
        let mut out_of_order = base_chain;
        let prev_end = out_of_order[idx - 1].checkpoint.segment.end_ms;
        out_of_order[idx].checkpoint.segment.start_ms = prev_end - 1;
        prop_assert_eq!(
            replay_session(out_of_order),
            Err(ReplayError::OutOfOrder { event_id: target_id })
        );
    }
}
