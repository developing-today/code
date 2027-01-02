#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
//! Property-based tests for `id_store::session_replay` (run 053119).
//!
//! Covers:
//! - Valid checkpoint chain permutation invariance, duplicate idempotence, and aggregate metrics
//! - Empty input and segment-sequence gap detection
//! - Fork, header change, signer change, broken predecessor link, out-of-order timestamp, and frame-count overflow rejection

use id_store::session_checkpoint::{
    MacScope, SegmentCheckpoint, SessionCheckpoint, SessionHeader,
};
use id_store::session_replay::{CheckpointEvent, ReplayError, replay_session};
use p2panda_core::{Hash, SigningKey, VerifyingKey};
use proptest::prelude::*;

fn key_for(seed: u8) -> VerifyingKey {
    SigningKey::from_bytes(&[seed; 32]).verifying_key()
}

fn make_header(owner_seed: u8, started_ms: u64, purpose: &str) -> SessionHeader {
    SessionHeader {
        session_id: Hash::digest(format!("session-{owner_seed}-{started_ms}").as_bytes()),
        purpose: purpose.to_owned(),
        participants: vec![key_for(owner_seed), key_for(owner_seed.wrapping_add(1))],
        started_ms,
        nonce: Hash::digest(b"nonce"),
        mac_key_commitment: Hash::digest(b"mac-key"),
        mac_scope: MacScope::PerParticipant,
    }
}

fn build_valid_chain(
    owner_seed: u8,
    started_ms: u64,
    specs: &[(u64, u64, u64, bool)],
) -> Vec<CheckpointEvent> {
    let header = make_header(owner_seed, started_ms, "replay audit");
    let owner = key_for(owner_seed);
    let mut prev_id: Option<Hash> = None;
    let mut cursor_ms = started_ms;
    let mut out = Vec::with_capacity(specs.len());

    for (idx, &(gap_ms, dur_ms, frame_count, has_audit)) in specs.iter().enumerate() {
        let seq = idx as u64;
        let start_ms = cursor_ms.saturating_add(gap_ms);
        let end_ms = start_ms.saturating_add(dur_ms);
        cursor_ms = end_ms;

        let event_id = Hash::digest(format!("evt-{owner_seed}-{seq}").as_bytes());
        let audit_blob = if has_audit {
            Some(Hash::digest(format!("blob-{seq}").as_bytes()))
        } else {
            None
        };
        let checkpoint = SessionCheckpoint {
            header: header.clone(),
            segment: SegmentCheckpoint {
                segment_seq: seq,
                prev_checkpoint: prev_id,
                root: Hash::digest(format!("root-{seq}").as_bytes()),
                event_count: frame_count,
                start_ms,
                end_ms,
                audit_blob,
            },
        };
        out.push(CheckpointEvent {
            event_id,
            author: owner,
            checkpoint,
        });
        prev_id = Some(event_id);
    }

    out
}

proptest! {
    #[test]
    fn valid_chain_is_permutation_and_duplicate_invariant(
        owner_seed in 1u8..50,
        started_ms in 0u64..100_000,
        specs in prop::collection::vec((0u64..500, 0u64..500, 0u64..1_000, any::<bool>()), 1..=10),
        dup_idx in 0usize..10,
    ) {
        let chain = build_valid_chain(owner_seed, started_ms, &specs);
        let expected_frames: u64 = specs.iter().map(|s| s.2).sum();
        let expected_blobs: Vec<Hash> = chain
            .iter()
            .filter_map(|e| e.checkpoint.segment.audit_blob)
            .collect();

        let r1 = replay_session(chain.clone()).unwrap();
        prop_assert_eq!(r1.segments, chain.len() as u64);
        prop_assert_eq!(r1.frames, expected_frames);
        prop_assert_eq!(r1.first_frame_ms, chain[0].checkpoint.segment.start_ms);
        prop_assert_eq!(
            r1.last_frame_ms,
            chain.last().unwrap().checkpoint.segment.end_ms
        );
        prop_assert_eq!(r1.head, chain.last().unwrap().event_id);
        prop_assert_eq!(r1.audit_blobs.clone(), expected_blobs);

        // Reverse order + duplicate entry must yield identical replay.
        let mut shuffled = chain.clone();
        shuffled.reverse();
        let extra = chain[dup_idx % chain.len()].clone();
        shuffled.push(extra);
        let r2 = replay_session(shuffled).unwrap();
        prop_assert_eq!(r1, r2);
    }

    #[test]
    fn empty_and_gap_chains_are_rejected(
        owner_seed in 1u8..50,
        started_ms in 0u64..10_000,
        len in 2usize..=8,
        drop_pos in 0usize..8,
    ) {
        prop_assert_eq!(replay_session(Vec::<CheckpointEvent>::new()), Err(ReplayError::Empty));

        let specs = vec![(5u64, 10u64, 3u64, false); len];
        let mut chain = build_valid_chain(owner_seed, started_ms, &specs);
        let idx = drop_pos % (len - 1);
        chain.remove(idx);

        prop_assert_eq!(
            replay_session(chain),
            Err(ReplayError::Gap {
                expected: idx as u64,
                found: (idx + 1) as u64,
            })
        );
    }

    #[test]
    fn fork_header_signer_link_time_and_overflow_errors_are_detected(
        owner_seed in 1u8..40,
        other_seed in 41u8..80,
        started_ms in 100u64..10_000,
    ) {
        let specs = vec![(10, 20, 5, false), (10, 20, 7, false)];
        let base = build_valid_chain(owner_seed, started_ms, &specs);

        // Fork on segment 1.
        let mut forked = base.clone();
        let mut alt = base[1].clone();
        alt.event_id = Hash::digest(b"fork-event-id");
        forked.push(alt);
        let fork_matched = matches!(
            replay_session(forked),
            Err(ReplayError::Fork { segment_seq: 1, .. })
        );
        prop_assert!(fork_matched);

        // HeaderChanged on segment 1.
        let mut hdr = base.clone();
        hdr[1].checkpoint.header.purpose = "tampered".to_owned();
        prop_assert_eq!(
            replay_session(hdr),
            Err(ReplayError::HeaderChanged {
                event_id: base[1].event_id
            })
        );

        // SignerChanged on segment 1.
        let mut signer = base.clone();
        signer[1].author = key_for(other_seed);
        prop_assert_eq!(
            replay_session(signer),
            Err(ReplayError::SignerChanged {
                event_id: base[1].event_id
            })
        );

        // BrokenLink on segment 1.
        let mut broken = base.clone();
        broken[1].checkpoint.segment.prev_checkpoint = Some(Hash::digest(b"wrong-prev"));
        prop_assert_eq!(
            replay_session(broken),
            Err(ReplayError::BrokenLink {
                event_id: base[1].event_id
            })
        );

        // OutOfOrder on segment 1 (starts before segment 0 ended, while still >= started_ms).
        let mut ooo = base.clone();
        ooo[1].checkpoint.segment.start_ms = ooo[0].checkpoint.segment.end_ms - 1;
        prop_assert_eq!(
            replay_session(ooo),
            Err(ReplayError::OutOfOrder {
                event_id: base[1].event_id
            })
        );

        // FrameCountOverflow across segment 0 and segment 1.
        let mut overflow = base;
        overflow[0].checkpoint.segment.event_count = u64::MAX;
        overflow[1].checkpoint.segment.event_count = 1;
        prop_assert_eq!(
            replay_session(overflow),
            Err(ReplayError::FrameCountOverflow)
        );
    }
}
