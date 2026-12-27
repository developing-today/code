//! Defensive offline-replay verification tests for `id_store::session_replay` (#22304).
//!
//! Covers out-of-order shuffled replay and exact-duplicate idempotency, empty
//! and missing-segment gap detection, same-segment fork/equivocation rejection,
//! broken `prev_checkpoint` link detection, header/signer mutation rejection,
//! overlapping segment timestamps (`OutOfOrder`), single-checkpoint validation
//! errors (`Invalid`), and `u64::MAX` frame-count overflow rejection.

use id_store::session_checkpoint::{MacScope, SegmentCheckpoint, SessionCheckpoint, SessionHeader};
use id_store::session_replay::{CheckpointEvent, ReplayError, replay_session};
use p2panda_core::{Hash, SigningKey, VerifyingKey};

fn vk(seed: u8) -> VerifyingKey {
    SigningKey::from_bytes(&[seed; 32]).verifying_key()
}

fn sample_header() -> SessionHeader {
    SessionHeader {
        session_id: Hash::digest(b"session-replay-93"),
        purpose: "offline-replay-audit".to_owned(),
        participants: vec![vk(1), vk(2)],
        started_ms: 10_000,
        nonce: Hash::digest(b"nonce-93"),
        mac_key_commitment: Hash::digest(b"mac-commit-93"),
        mac_scope: MacScope::PerParticipant,
    }
}

fn ev_id(seq: u64) -> Hash {
    Hash::digest(format!("seg-event-{seq}").as_bytes())
}

fn seg(seq: u64) -> CheckpointEvent {
    CheckpointEvent {
        event_id: ev_id(seq),
        author: vk(1),
        checkpoint: SessionCheckpoint {
            header: sample_header(),
            segment: SegmentCheckpoint {
                segment_seq: seq,
                prev_checkpoint: seq.checked_sub(1).map(ev_id),
                root: Hash::digest(format!("seg-root-{seq}").as_bytes()),
                event_count: 50,
                start_ms: 10_000 + seq * 1_000,
                end_ms: 10_000 + seq * 1_000 + 800,
                audit_blob: (seq % 2 == 1).then(|| Hash::digest(format!("blob-{seq}").as_bytes())),
            },
        },
    }
}

#[test]
fn shuffled_chain_with_exact_duplicates_replays_deterministically() {
    let events = vec![seg(3), seg(1), seg(0), seg(2), seg(1), seg(3)];
    let replay = replay_session(events).expect("valid shuffled chain replays");
    assert_eq!(replay.header, sample_header());
    assert_eq!(replay.owner, vk(1));
    assert_eq!(replay.segments, 4);
    assert_eq!(replay.frames, 200);
    assert_eq!(replay.first_frame_ms, 10_000);
    assert_eq!(replay.last_frame_ms, 13_800);
    assert_eq!(replay.head, ev_id(3));
    assert_eq!(
        replay.audit_blobs,
        vec![Hash::digest(b"blob-1"), Hash::digest(b"blob-3")]
    );
}

#[test]
fn empty_chain_missing_genesis_and_interior_gaps_rejected() {
    assert_eq!(replay_session(Vec::new()), Err(ReplayError::Empty));
    assert_eq!(
        replay_session(vec![seg(1), seg(2)]),
        Err(ReplayError::Gap {
            expected: 0,
            found: 1,
        })
    );
    assert_eq!(
        replay_session(vec![seg(0), seg(1), seg(4)]),
        Err(ReplayError::Gap {
            expected: 2,
            found: 4,
        })
    );
}

#[test]
fn same_segment_fork_with_distinct_event_id_or_root_rejected() {
    let mut forked = seg(1);
    forked.event_id = Hash::digest(b"forked-seg-1");
    forked.checkpoint.segment.root = Hash::digest(b"forked-root-1");
    assert_eq!(
        replay_session(vec![seg(0), seg(1), forked]),
        Err(ReplayError::Fork {
            segment_seq: 1,
            first: ev_id(1),
            second: Hash::digest(b"forked-seg-1"),
        })
    );
}

#[test]
fn broken_prev_link_header_mutation_and_signer_change_rejected() {
    // Segment 2 skipping segment 1's event_id -> BrokenLink.
    let mut bad_link = seg(2);
    bad_link.checkpoint.segment.prev_checkpoint = Some(ev_id(0));
    assert_eq!(
        replay_session(vec![seg(0), seg(1), bad_link]),
        Err(ReplayError::BrokenLink { event_id: ev_id(2) })
    );

    // Segment 1 mutating header purpose -> HeaderChanged.
    let mut bad_header = seg(1);
    bad_header.checkpoint.header.purpose = "tampered-purpose".to_owned();
    assert_eq!(
        replay_session(vec![seg(0), bad_header]),
        Err(ReplayError::HeaderChanged { event_id: ev_id(1) })
    );

    // Segment 1 signed by another participant key -> SignerChanged.
    let mut bad_signer = seg(1);
    bad_signer.author = vk(2);
    assert_eq!(
        replay_session(vec![seg(0), bad_signer]),
        Err(ReplayError::SignerChanged { event_id: ev_id(1) })
    );
}

#[test]
fn touching_timestamps_allowed_while_overlapping_timestamps_rejected() {
    // Exact boundary: segment 1 starting at segment 0's end_ms is allowed.
    let mut touching = seg(1);
    touching.checkpoint.segment.start_ms = seg(0).checkpoint.segment.end_ms;
    assert!(replay_session(vec![seg(0), touching]).is_ok());

    // Starting 1ms before segment 0 ended fails with OutOfOrder.
    let mut overlapping = seg(1);
    overlapping.checkpoint.segment.start_ms = seg(0).checkpoint.segment.end_ms - 1;
    assert_eq!(
        replay_session(vec![seg(0), overlapping]),
        Err(ReplayError::OutOfOrder { event_id: ev_id(1) })
    );
}

#[test]
fn invalid_single_checkpoint_and_frame_count_overflow_rejected() {
    // Segment 0 carrying a non-None prev_checkpoint fails single-event validation.
    let mut bad_genesis = seg(0);
    bad_genesis.checkpoint.segment.prev_checkpoint = Some(Hash::digest(b"spurious"));
    assert!(matches!(
        replay_session(vec![bad_genesis]),
        Err(ReplayError::Invalid { event_id, .. }) if event_id == ev_id(0)
    ));

    // Cumulative frame count overflowing u64::MAX fails with FrameCountOverflow.
    let mut huge0 = seg(0);
    huge0.checkpoint.segment.event_count = u64::MAX;
    assert_eq!(
        replay_session(vec![huge0, seg(1)]),
        Err(ReplayError::FrameCountOverflow)
    );
}
