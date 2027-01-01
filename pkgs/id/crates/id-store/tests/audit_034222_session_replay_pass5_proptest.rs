//! Pass-5 property-based audit tests for `id_store::session_replay` (Refs #22304).
//!
//! Validates:
//! - Permutation and duplicate-delivery invariance of `replay_session` over multi-segment
//!   chains, verifying exact segment counts, frame totals, time bounds, head, and audit blobs.
//! - Fail-closed rejection of `Empty`, `Gap`, `BrokenLink`, `Fork`, `SignerChanged`, and
//!   `OutOfOrder` chains.

use id_store::session_checkpoint::{MacScope, SegmentCheckpoint, SessionCheckpoint, SessionHeader};
use id_store::session_replay::{CheckpointEvent, ReplayError, replay_session};
use p2panda_core::{Hash, SigningKey, VerifyingKey};
use proptest::prelude::*;

fn verifying_key(seed: [u8; 32]) -> VerifyingKey {
    SigningKey::from_bytes(&seed).verifying_key()
}

fn make_header(owner: VerifyingKey, session_seed: [u8; 16], started_ms: u64) -> SessionHeader {
    SessionHeader {
        session_id: Hash::digest(&session_seed),
        purpose: "audit-replay".to_owned(),
        participants: vec![owner],
        started_ms,
        nonce: Hash::digest(b"audit-nonce"),
        mac_key_commitment: Hash::digest(b"audit-mac"),
        mac_scope: MacScope::PerParticipant,
    }
}

fn make_chain(
    owner: VerifyingKey,
    header: &SessionHeader,
    counts: &[u64],
    durations: &[u64],
    audit_flags: &[bool],
) -> Vec<CheckpointEvent> {
    let mut out = Vec::with_capacity(counts.len());
    let mut cursor_ms = header.started_ms;
    let mut prev_id: Option<Hash> = None;

    for (idx, ((&count, &dur), &has_audit)) in counts
        .iter()
        .zip(durations.iter())
        .zip(audit_flags.iter())
        .enumerate()
    {
        let seq = idx as u64;
        let event_id = Hash::digest(format!("evt-{seq}-{count}-{cursor_ms}").as_bytes());
        let start_ms = cursor_ms;
        let end_ms = start_ms.saturating_add(dur);
        let audit_blob = has_audit.then(|| Hash::digest(format!("audit-{seq}").as_bytes()));
        out.push(CheckpointEvent {
            event_id,
            author: owner,
            checkpoint: SessionCheckpoint {
                header: header.clone(),
                segment: SegmentCheckpoint {
                    segment_seq: seq,
                    prev_checkpoint: prev_id,
                    root: Hash::digest(format!("root-{seq}").as_bytes()),
                    event_count: count,
                    start_ms,
                    end_ms,
                    audit_blob,
                },
            },
        });
        prev_id = Some(event_id);
        cursor_ms = end_ms;
    }
    out
}

proptest! {
    #[test]
    fn permutation_and_duplicate_invariance(
        owner_seed in any::<[u8; 32]>(),
        session_seed in any::<[u8; 16]>(),
        started_ms in 1_u64..100_000,
        len in 1_usize..6,
        counts in prop::collection::vec(1_u64..500, 6),
        durations in prop::collection::vec(0_u64..500, 6),
        audit_flags in prop::collection::vec(any::<bool>(), 6),
        dup_idx in any::<usize>(),
    ) {
        let owner = verifying_key(owner_seed);
        let header = make_header(owner, session_seed, started_ms);
        let chain = make_chain(
            owner,
            &header,
            &counts[..len],
            &durations[..len],
            &audit_flags[..len],
        );

        let expected_frames: u64 = counts[..len].iter().copied().sum();
        let expected_audits: Vec<Hash> = chain
            .iter()
            .filter_map(|e| e.checkpoint.segment.audit_blob)
            .collect();
        let expected_head = chain[len - 1].event_id;
        let expected_last_ms = chain[len - 1].checkpoint.segment.end_ms;

        // Reversed order + duplicate event must produce identical SessionReplay.
        let mut shuffled: Vec<CheckpointEvent> = chain.iter().rev().cloned().collect();
        shuffled.push(chain[dup_idx % len].clone());

        let r1 = replay_session(chain)
            .map_err(|err| TestCaseError::fail(format!("ordered replay failed: {err}")))?;
        let r2 = replay_session(shuffled)
            .map_err(|err| TestCaseError::fail(format!("shuffled replay failed: {err}")))?;

        prop_assert_eq!(&r1, &r2);
        prop_assert_eq!(r1.owner, owner);
        prop_assert_eq!(r1.segments, len as u64);
        prop_assert_eq!(r1.frames, expected_frames);
        prop_assert_eq!(r1.first_frame_ms, started_ms);
        prop_assert_eq!(r1.last_frame_ms, expected_last_ms);
        prop_assert_eq!(r1.head, expected_head);
        prop_assert_eq!(r1.audit_blobs, expected_audits);
    }

    #[test]
    fn gap_and_broken_link_are_rejected(
        owner_seed in any::<[u8; 32]>(),
        session_seed in any::<[u8; 16]>(),
        drop_pos in 0_usize..3,
    ) {
        prop_assert_eq!(replay_session(Vec::new()), Err(ReplayError::Empty));

        let owner = verifying_key(owner_seed);
        let header = make_header(owner, session_seed, 1_000);
        let chain = make_chain(owner, &header, &[10, 20, 30, 40], &[5, 5, 5, 5], &[false; 4]);

        // Dropping segment `drop_pos` produces Gap { expected: drop_pos, found: drop_pos + 1 }.
        let mut with_gap = chain.clone();
        with_gap.remove(drop_pos);
        prop_assert_eq!(
            replay_session(with_gap),
            Err(ReplayError::Gap {
                expected: drop_pos as u64,
                found: (drop_pos + 1) as u64,
            })
        );

        // Corrupting prev_checkpoint on segment 1 produces BrokenLink.
        let mut broken = chain;
        broken[1].checkpoint.segment.prev_checkpoint = Some(Hash::digest(b"wrong-link"));
        let broken_id = broken[1].event_id;
        prop_assert_eq!(
            replay_session(broken),
            Err(ReplayError::BrokenLink { event_id: broken_id })
        );
    }

    #[test]
    fn fork_signer_change_and_out_of_order_are_rejected(
        owner_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        session_seed in any::<[u8; 16]>(),
    ) {
        prop_assume!(owner_seed != other_seed);
        let owner = verifying_key(owner_seed);
        let other = verifying_key(other_seed);
        let header = make_header(owner, session_seed, 1_000);
        let chain = make_chain(owner, &header, &[10, 20], &[50, 50], &[false, false]);

        // Fork: two distinct checkpoints at segment 1.
        let mut forked = chain.clone();
        let mut alt = chain[1].clone();
        alt.event_id = Hash::digest(b"forked-event");
        forked.push(alt);
        let forked_err = matches!(
            replay_session(forked),
            Err(ReplayError::Fork { segment_seq: 1, .. })
        );
        prop_assert!(forked_err);

        // Signer change on segment 1 -> SignerChanged.
        let mut wrong_signer = chain.clone();
        wrong_signer[1].author = other;
        let seg1_id = wrong_signer[1].event_id;
        prop_assert_eq!(
            replay_session(wrong_signer),
            Err(ReplayError::SignerChanged { event_id: seg1_id })
        );

        // Out-of-order timestamps: segment 1 starts before segment 0 ended.
        let mut ooo = chain;
        ooo[1].checkpoint.segment.start_ms = 1_010;
        ooo[1].checkpoint.segment.end_ms = 1_020;
        prop_assert_eq!(
            replay_session(ooo),
            Err(ReplayError::OutOfOrder { event_id: seg1_id })
        );
    }
}
