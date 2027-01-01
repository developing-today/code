//! Pass-3 property-based audit tests for `id_store::session_replay`
//! (Refs #22304, #2036).
//!
//! Validates:
//! - Order-independent and duplicate-tolerant `replay_session` over arbitrary
//!   valid checkpoint chains: exact `segments`, `frames`, `first_frame_ms`,
//!   `last_frame_ms`, `head`, and segment-ordered `audit_blobs`.
//! - Fail-closed error classification for every chain integrity break:
//!   `Empty`, `Gap`, `Fork`, `BrokenLink`, `SignerChanged`, `HeaderChanged`,
//!   `OutOfOrder`, and `FrameCountOverflow`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::session_checkpoint::{MacScope, SegmentCheckpoint, SessionCheckpoint, SessionHeader};
use id_store::session_replay::{CheckpointEvent, ReplayError, replay_session};
use p2panda_core::{Hash, SigningKey, VerifyingKey};
use proptest::prelude::*;

fn verifying_key(seed_byte: u8) -> VerifyingKey {
    SigningKey::from_bytes(&[seed_byte; 32]).verifying_key()
}

fn make_header(
    purpose: &str,
    started_ms: u64,
    owner: VerifyingKey,
    peer: VerifyingKey,
) -> SessionHeader {
    SessionHeader {
        session_id: Hash::digest(format!("sess-{purpose}-{started_ms}").as_bytes()),
        purpose: purpose.to_owned(),
        participants: vec![owner, peer],
        started_ms,
        nonce: Hash::digest(b"replay-nonce"),
        mac_key_commitment: Hash::digest(b"replay-mac-key"),
        mac_scope: MacScope::PerParticipant,
    }
}

fn seg_event_id(seq: u64, tag: u8) -> Hash {
    let mut buf = [0u8; 9];
    buf[..8].copy_from_slice(&seq.to_le_bytes());
    buf[8] = tag;
    Hash::digest(buf)
}

fn build_valid_chain(
    owner: VerifyingKey,
    header: &SessionHeader,
    specs: &[(u64, u64, u64, bool)],
) -> Vec<CheckpointEvent> {
    let mut out = Vec::with_capacity(specs.len());
    let mut cursor_ms = header.started_ms;
    for (idx, &(frames, gap_ms, dur_ms, has_audit)) in specs.iter().enumerate() {
        let seq = idx as u64;
        let start_ms = cursor_ms.saturating_add(gap_ms);
        let end_ms = start_ms.saturating_add(dur_ms);
        cursor_ms = end_ms;

        let event_id = seg_event_id(seq, 0);
        let prev_checkpoint = seq.checked_sub(1).map(|p| seg_event_id(p, 0));
        let audit_blob = has_audit.then(|| Hash::digest(format!("audit-{seq}").as_bytes()));

        out.push(CheckpointEvent {
            event_id,
            author: owner,
            checkpoint: SessionCheckpoint {
                header: header.clone(),
                segment: SegmentCheckpoint {
                    segment_seq: seq,
                    prev_checkpoint,
                    root: Hash::digest(format!("root-{seq}").as_bytes()),
                    event_count: frames,
                    start_ms,
                    end_ms,
                    audit_blob,
                },
            },
        });
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `replay_session` must be invariant to arbitrary input reordering and
    /// duplicate delivery of identical events, summing frames and collecting
    /// `audit_blobs` in exact segment order.
    #[test]
    fn prop_replay_session_permutation_and_dedup_invariance(
        started_ms in 1_000u64..=100_000u64,
        specs in prop::collection::vec(
            (1u64..=1_000u64, 0u64..=500u64, 0u64..=500u64, any::<bool>()),
            1..=10,
        ),
        dup_idx in 0usize..=10usize,
    ) {
        let owner = verifying_key(1);
        let peer = verifying_key(2);
        let header = make_header("pass3-replay", started_ms, owner, peer);
        let chain = build_valid_chain(owner, &header, &specs);

        let expected_frames: u64 = specs.iter().map(|(f, _, _, _)| *f).sum();
        let expected_first_ms = chain.first().unwrap().checkpoint.segment.start_ms;
        let expected_last_ms = chain.last().unwrap().checkpoint.segment.end_ms;
        let expected_head = chain.last().unwrap().event_id;
        let expected_audits: Vec<Hash> = chain
            .iter()
            .filter_map(|e| e.checkpoint.segment.audit_blob)
            .collect();

        // Reversed + one duplicate event.
        let mut shuffled = chain.clone();
        shuffled.reverse();
        shuffled.push(chain[dup_idx % chain.len()].clone());

        let replay_fwd = replay_session(chain).unwrap();
        let replay_shuf = replay_session(shuffled).unwrap();

        assert_eq!(replay_fwd, replay_shuf);
        assert_eq!(replay_fwd.header, header);
        assert_eq!(replay_fwd.owner, owner);
        assert_eq!(replay_fwd.segments, specs.len() as u64);
        assert_eq!(replay_fwd.frames, expected_frames);
        assert_eq!(replay_fwd.first_frame_ms, expected_first_ms);
        assert_eq!(replay_fwd.last_frame_ms, expected_last_ms);
        assert_eq!(replay_fwd.head, expected_head);
        assert_eq!(replay_fwd.audit_blobs, expected_audits);
    }

    /// `replay_session` must fail closed with the exact `ReplayError` variant
    /// on empty input, missing segments (`Gap`), conflicting checkpoints for a
    /// segment (`Fork`), wrong `prev_checkpoint` (`BrokenLink`), different
    /// signer (`SignerChanged`), mutated header (`HeaderChanged`), overlapping
    /// timestamps (`OutOfOrder`), and `u64::MAX` frame overflow
    /// (`FrameCountOverflow`).
    #[test]
    fn prop_replay_session_fail_closed_on_gap_fork_broken_link_signer_and_order(
        started_ms in 10_000u64..=100_000u64,
        len in 3usize..=7usize,
    ) {
        assert_eq!(replay_session(Vec::new()), Err(ReplayError::Empty));

        let owner = verifying_key(10);
        let other = verifying_key(11);
        let header = make_header("fault-check", started_ms, owner, other);
        let specs: Vec<(u64, u64, u64, bool)> = (0..len).map(|_| (50, 100, 200, false)).collect();
        let base = build_valid_chain(owner, &header, &specs);

        // 1. Gap: drop segment 1.
        let mut with_gap = base.clone();
        with_gap.remove(1);
        assert_eq!(
            replay_session(with_gap),
            Err(ReplayError::Gap {
                expected: 1,
                found: 2,
            })
        );

        // 2. Fork: add a second distinct event_id for segment 1.
        let mut with_fork = base.clone();
        let mut fork_ev = base[1].clone();
        fork_ev.event_id = seg_event_id(1, 99);
        with_fork.push(fork_ev);
        assert!(matches!(
            replay_session(with_fork),
            Err(ReplayError::Fork { segment_seq: 1, .. })
        ));

        // 3. BrokenLink: point segment 2's prev_checkpoint at segment 0.
        let mut with_broken = base.clone();
        with_broken[2].checkpoint.segment.prev_checkpoint = Some(base[0].event_id);
        assert_eq!(
            replay_session(with_broken),
            Err(ReplayError::BrokenLink {
                event_id: base[2].event_id,
            })
        );

        // 4. SignerChanged: segment 1 signed by another key.
        let mut with_signer = base.clone();
        with_signer[1].author = other;
        assert_eq!(
            replay_session(with_signer),
            Err(ReplayError::SignerChanged {
                event_id: base[1].event_id,
            })
        );

        // 5. HeaderChanged: segment 1 carries a different purpose.
        let mut with_hdr = base.clone();
        with_hdr[1].checkpoint.header.purpose = "tampered".to_owned();
        assert_eq!(
            replay_session(with_hdr),
            Err(ReplayError::HeaderChanged {
                event_id: base[1].event_id,
            })
        );

        // 6. OutOfOrder: segment 1 starts before segment 0 ended.
        let mut with_ooo = base.clone();
        with_ooo[1].checkpoint.segment.start_ms = base[0].checkpoint.segment.end_ms - 1;
        assert_eq!(
            replay_session(with_ooo),
            Err(ReplayError::OutOfOrder {
                event_id: base[1].event_id,
            })
        );

        // 7. FrameCountOverflow: segment 0 has u64::MAX frames and segment 1 has 1.
        let mut with_ovf = base.clone();
        with_ovf[0].checkpoint.segment.event_count = u64::MAX;
        with_ovf[1].checkpoint.segment.event_count = 1;
        assert_eq!(
            replay_session(with_ovf),
            Err(ReplayError::FrameCountOverflow)
        );
    }
}
