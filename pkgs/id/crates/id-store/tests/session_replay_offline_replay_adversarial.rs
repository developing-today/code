//! Defensive offline-replay adversarial tests for `id_store::session_replay`
//! (Refs #22304).
//!
//! Covers permutation-invariant replay and audit-blob ordering, equivocation /
//! fork detection on any diverging field, signed-once session header and owner
//! continuity, boundary timestamps, single-event validation precedence, and
//! `u64::MAX` frame-count saturation / overflow protection.

use id_store::session_checkpoint::{
    MacScope, SegmentCheckpoint, SessionCheckpoint, SessionHeader,
};
use id_store::session_replay::{CheckpointEvent, ReplayError, SessionReplay, replay_session};
use p2panda_core::{Hash, SigningKey, VerifyingKey};

fn key(seed: u8) -> VerifyingKey {
    SigningKey::from_bytes(&[seed; 32]).verifying_key()
}

fn base_header() -> SessionHeader {
    SessionHeader {
        session_id: Hash::digest(b"run138-session-id"),
        purpose: "offline-replay-audit".to_owned(),
        participants: vec![key(1), key(2)],
        started_ms: 10_000,
        nonce: Hash::digest(b"run138-nonce"),
        mac_key_commitment: Hash::digest(b"run138-mac-commitment"),
        mac_scope: MacScope::PerParticipant,
    }
}

fn checkpoint_id(seq: u64) -> Hash {
    Hash::digest(format!("run138-checkpoint-{seq}").as_bytes())
}

fn make_segment(seq: u64) -> CheckpointEvent {
    let start_ms = 10_000 + seq * 1_000;
    CheckpointEvent {
        event_id: checkpoint_id(seq),
        author: key(1),
        checkpoint: SessionCheckpoint {
            header: base_header(),
            segment: SegmentCheckpoint {
                segment_seq: seq,
                prev_checkpoint: seq.checked_sub(1).map(checkpoint_id),
                root: Hash::digest(format!("run138-root-{seq}").as_bytes()),
                event_count: 50,
                start_ms,
                end_ms: start_ms + 1_000,
                audit_blob: Some(Hash::digest(format!("run138-audit-{seq}").as_bytes())),
            },
        },
    }
}

#[test]
fn permutation_invariance_idempotent_duplicates_and_ordered_audit_blobs() {
    let s0 = make_segment(0);
    let s1 = make_segment(1);
    let s2 = make_segment(2);
    let s3 = make_segment(3);

    // Reverse and interleaved order with exact byte-identical repeats must yield
    // the exact same SessionReplay with audit_blobs in segment_seq order.
    let shuffled = vec![
        s3.clone(),
        s1.clone(),
        s2.clone(),
        s0.clone(),
        s1.clone(),
        s3.clone(),
    ];
    let in_order = vec![s0, s1, s2, s3];

    let r_shuffled = replay_session(shuffled);
    let r_ordered = replay_session(in_order);
    assert_eq!(r_shuffled, r_ordered);

    let expected_blobs = (0..4u64)
        .map(|seq| Hash::digest(format!("run138-audit-{seq}").as_bytes()))
        .collect::<Vec<_>>();
    assert_eq!(
        r_shuffled,
        Ok(SessionReplay {
            header: base_header(),
            owner: key(1),
            segments: 4,
            frames: 200,
            first_frame_ms: 10_000,
            last_frame_ms: 14_000,
            head: checkpoint_id(3),
            audit_blobs: expected_blobs,
        })
    );
}

#[test]
fn equivocation_fork_detected_on_diverging_event_id_root_audit_blob_or_author() {
    // 1. Different event_id and root for the same segment_seq.
    let mut fork_root = make_segment(1);
    fork_root.event_id = Hash::digest(b"fork-event-id");
    fork_root.checkpoint.segment.root = Hash::digest(b"fork-root");
    assert_eq!(
        replay_session(vec![make_segment(0), make_segment(1), fork_root.clone()]),
        Err(ReplayError::Fork {
            segment_seq: 1,
            first: checkpoint_id(1),
            second: fork_root.event_id,
        })
    );

    // 2. Same event_id but tampered audit_blob (tests full CheckpointEvent equality check).
    let mut fork_blob = make_segment(1);
    fork_blob.checkpoint.segment.audit_blob = Some(Hash::digest(b"tampered-audit-blob"));
    assert_eq!(
        replay_session(vec![make_segment(0), make_segment(1), fork_blob]),
        Err(ReplayError::Fork {
            segment_seq: 1,
            first: checkpoint_id(1),
            second: checkpoint_id(1),
        })
    );

    // 3. Same event_id but different author on the same segment_seq.
    let mut fork_author = make_segment(0);
    fork_author.author = key(2);
    assert_eq!(
        replay_session(vec![make_segment(0), fork_author]),
        Err(ReplayError::Fork {
            segment_seq: 0,
            first: checkpoint_id(0),
            second: checkpoint_id(0),
        })
    );
}

#[test]
fn signed_once_header_immutability_and_owner_continuity_reject_all_field_drift() {
    // Mutating any SessionHeader field on segment 1 must trigger HeaderChanged.
    let mut changed_session_id = make_segment(1);
    changed_session_id.checkpoint.header.session_id = Hash::digest(b"other-session");
    assert_eq!(
        replay_session(vec![make_segment(0), changed_session_id]),
        Err(ReplayError::HeaderChanged {
            event_id: checkpoint_id(1),
        })
    );

    let mut changed_nonce = make_segment(1);
    changed_nonce.checkpoint.header.nonce = Hash::digest(b"other-nonce");
    assert_eq!(
        replay_session(vec![make_segment(0), changed_nonce]),
        Err(ReplayError::HeaderChanged {
            event_id: checkpoint_id(1),
        })
    );

    let mut changed_mac_commit = make_segment(1);
    changed_mac_commit.checkpoint.header.mac_key_commitment = Hash::digest(b"other-mac");
    assert_eq!(
        replay_session(vec![make_segment(0), changed_mac_commit]),
        Err(ReplayError::HeaderChanged {
            event_id: checkpoint_id(1),
        })
    );

    let mut changed_mac_scope = make_segment(1);
    changed_mac_scope.checkpoint.header.mac_scope = MacScope::Shared;
    assert_eq!(
        replay_session(vec![make_segment(0), changed_mac_scope]),
        Err(ReplayError::HeaderChanged {
            event_id: checkpoint_id(1),
        })
    );

    let mut changed_purpose = make_segment(1);
    changed_purpose.checkpoint.header.purpose = "hijacked-purpose".to_owned();
    assert_eq!(
        replay_session(vec![make_segment(0), changed_purpose]),
        Err(ReplayError::HeaderChanged {
            event_id: checkpoint_id(1),
        })
    );

    // Changing author on segment 1 must trigger SignerChanged.
    let mut changed_owner = make_segment(1);
    changed_owner.author = key(2);
    assert_eq!(
        replay_session(vec![make_segment(0), changed_owner]),
        Err(ReplayError::SignerChanged {
            event_id: checkpoint_id(1),
        })
    );
}

#[test]
fn chain_gaps_broken_links_timestamp_boundaries_and_single_event_invalidity() {
    // Empty input -> Empty.
    assert_eq!(replay_session(Vec::new()), Err(ReplayError::Empty));

    // Missing segment 0 -> Gap { expected: 0, found: 1 }.
    assert_eq!(
        replay_session(vec![make_segment(1)]),
        Err(ReplayError::Gap {
            expected: 0,
            found: 1,
        })
    );

    // Interior gap -> Gap { expected: 1, found: 2 }.
    assert_eq!(
        replay_session(vec![make_segment(0), make_segment(2)]),
        Err(ReplayError::Gap {
            expected: 1,
            found: 2,
        })
    );

    // Broken prev_checkpoint link (points to segment 0 instead of segment 1).
    let mut broken = make_segment(2);
    broken.checkpoint.segment.prev_checkpoint = Some(checkpoint_id(0));
    assert_eq!(
        replay_session(vec![make_segment(0), make_segment(1), broken]),
        Err(ReplayError::BrokenLink {
            event_id: checkpoint_id(2),
        })
    );

    // Exact timestamp boundary: segment 1 starting at segment 0's end_ms is valid,
    // while 1 ms earlier fails with OutOfOrder.
    let s0 = make_segment(0); // 10_000..=11_000
    let mut s1_exact = make_segment(1);
    s1_exact.checkpoint.segment.start_ms = 11_000;
    s1_exact.checkpoint.segment.end_ms = 11_000;
    assert!(replay_session(vec![s0.clone(), s1_exact]).is_ok());

    let mut s1_early = make_segment(1);
    s1_early.checkpoint.segment.start_ms = 10_999;
    s1_early.checkpoint.segment.end_ms = 12_000;
    assert_eq!(
        replay_session(vec![s0, s1_early]),
        Err(ReplayError::OutOfOrder {
            event_id: checkpoint_id(1),
        })
    );

    // Single-event validation failures surface as ReplayError::Invalid:
    // (a) segment 0 with a non-None prev_checkpoint.
    let mut s0_with_prev = make_segment(0);
    s0_with_prev.checkpoint.segment.prev_checkpoint = Some(Hash::digest(b"bogus"));
    assert!(matches!(
        replay_session(vec![s0_with_prev]),
        Err(ReplayError::Invalid { event_id, .. }) if event_id == checkpoint_id(0)
    ));

    // (b) segment with end_ms < start_ms.
    let mut reversed_time = make_segment(0);
    reversed_time.checkpoint.segment.start_ms = 10_500;
    reversed_time.checkpoint.segment.end_ms = 10_499;
    assert!(matches!(
        replay_session(vec![reversed_time]),
        Err(ReplayError::Invalid { event_id, .. }) if event_id == checkpoint_id(0)
    ));

    // (c) segment starting before header.started_ms.
    let mut before_start = make_segment(0);
    before_start.checkpoint.segment.start_ms = 9_999;
    assert!(matches!(
        replay_session(vec![before_start]),
        Err(ReplayError::Invalid { event_id, .. }) if event_id == checkpoint_id(0)
    ));

    // (d) duplicate participant in header.
    let mut dup_part = make_segment(0);
    dup_part.checkpoint.header.participants = vec![key(1), key(1)];
    assert!(matches!(
        replay_session(vec![dup_part]),
        Err(ReplayError::Invalid { event_id, .. }) if event_id == checkpoint_id(0)
    ));
}

#[test]
fn frame_count_exact_u64_max_succeeds_and_plus_one_overflows_closed() {
    let mut s0 = make_segment(0);
    s0.checkpoint.segment.event_count = u64::MAX - 10;

    let mut s1_exact = make_segment(1);
    s1_exact.checkpoint.segment.event_count = 10;

    let exact_res = replay_session(vec![s0.clone(), s1_exact]);
    assert!(matches!(
        exact_res,
        Ok(SessionReplay {
            segments: 2,
            frames: u64::MAX,
            ..
        })
    ));

    let mut s1_overflow = make_segment(1);
    s1_overflow.checkpoint.segment.event_count = 11;
    assert_eq!(
        replay_session(vec![s0, s1_overflow]),
        Err(ReplayError::FrameCountOverflow)
    );
}
