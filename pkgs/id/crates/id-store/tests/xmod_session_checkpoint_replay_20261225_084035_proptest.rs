//! Cross-module property-based tests for `id_store::session_checkpoint` and
//! `id_store::session_replay` (Refs #4405).
//!
//! Exercises `CheckpointPolicy` thresholds, `check_session_checkpoint` field
//! validation (kind, purpose length/NFC, participant bounds/uniqueness, segment
//! link and timestamp bounds), JSON serde round-trips, `replay_session`
//! permutation invariance and duplicate-delivery idempotence, gap/fork/link/
//! time-order/header-change/signer-change rejection, and `u64` frame-count
//! overflow protection.

use id_store::session_checkpoint::{
    CHECKPOINT_KIND, CheckpointError, CheckpointPolicy, DEFAULT_CHECKPOINT_EVENT_LIMIT,
    DEFAULT_CHECKPOINT_INTERVAL_MS, MAX_PARTICIPANTS, MAX_PURPOSE_BYTES, MacScope,
    SegmentCheckpoint, SessionCheckpoint, SessionHeader, check_session_checkpoint,
    is_checkpoint_kind,
};
use id_store::session_replay::{CheckpointEvent, ReplayError, replay_session};
use p2panda_core::{Hash, SigningKey, VerifyingKey};
use proptest::prelude::*;

fn verifying_key(byte: u8) -> VerifyingKey {
    SigningKey::from_bytes(&[byte; 32]).verifying_key()
}

fn make_header(purpose: String, started_ms: u64, scope: MacScope) -> SessionHeader {
    SessionHeader {
        session_id: Hash::digest(b"session-id-prop"),
        purpose,
        participants: vec![verifying_key(1), verifying_key(2)],
        started_ms,
        nonce: Hash::digest(b"nonce-prop"),
        mac_key_commitment: Hash::digest(b"mac-key-prop"),
        mac_scope: scope,
    }
}

fn build_chain(
    header: &SessionHeader,
    owner: VerifyingKey,
    seg_specs: &[(u64, u64, u64, bool)],
) -> Result<Vec<CheckpointEvent>, TestCaseError> {
    let mut events = Vec::with_capacity(seg_specs.len());
    let mut cursor_ms = header.started_ms;
    let mut prev_id: Option<Hash> = None;

    for (idx, &(frames, gap_ms, dur_ms, with_blob)) in seg_specs.iter().enumerate() {
        let seq = u64::try_from(idx)
            .map_err(|err| TestCaseError::fail(format!("seq conversion: {err}")))?;
        let start_ms = cursor_ms.saturating_add(gap_ms);
        let end_ms = start_ms.saturating_add(dur_ms);
        let event_id = Hash::digest(format!("evt-{seq}-{frames}-{start_ms}-{end_ms}").as_bytes());
        let audit_blob = if with_blob {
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
                event_count: frames,
                start_ms,
                end_ms,
                audit_blob,
            },
        };
        events.push(CheckpointEvent {
            event_id,
            author: owner,
            checkpoint,
        });
        prev_id = Some(event_id);
        cursor_ms = end_ms;
    }
    Ok(events)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_checkpoint_policy_and_single_checkpoint_field_bounds(
        event_limit in 1u64..1000u64,
        interval_ms in 1u64..10_000u64,
        event_count in 0u64..1200u64,
        elapsed_ms in 0u64..12_000u64,
        started_ms in 100u64..10_000u64,
        dur_ms in 0u64..5_000u64,
        purpose_body in "[a-z0-9 _-]{1,24}",
        use_shared in any::<bool>(),
    ) {
        let default_policy = CheckpointPolicy::default();
        prop_assert_eq!(default_policy.event_limit, DEFAULT_CHECKPOINT_EVENT_LIMIT);
        prop_assert_eq!(default_policy.interval_ms, DEFAULT_CHECKPOINT_INTERVAL_MS);

        let policy = CheckpointPolicy {
            event_limit,
            interval_ms,
        };
        prop_assert_eq!(
            policy.is_due(event_count, elapsed_ms),
            event_count >= event_limit || elapsed_ms >= interval_ms
        );

        let scope = if use_shared {
            MacScope::Shared
        } else {
            MacScope::PerParticipant
        };
        let header = make_header(purpose_body, started_ms, scope);
        prop_assert_eq!(header.participant_count(), 2);

        let segment = SegmentCheckpoint {
            segment_seq: 0,
            prev_checkpoint: None,
            root: Hash::digest(b"root-0"),
            event_count,
            start_ms: started_ms,
            end_ms: started_ms + dur_ms,
            audit_blob: Some(Hash::digest(b"blob-0")),
        };
        prop_assert_eq!(segment.duration_ms(), dur_ms);
        prop_assert!(segment.has_audit_blob());

        let cp = SessionCheckpoint { header, segment };
        prop_assert!(is_checkpoint_kind(CHECKPOINT_KIND));
        prop_assert!(!is_checkpoint_kind("session.other"));
        prop_assert!(check_session_checkpoint(CHECKPOINT_KIND, &cp).is_ok());

        // JSON round-trip preserves exact equality.
        let encoded = serde_json::to_string(&cp)
            .map_err(|err| TestCaseError::fail(format!("serialize checkpoint: {err}")))?;
        let decoded: SessionCheckpoint = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(format!("deserialize checkpoint: {err}")))?;
        prop_assert_eq!(&decoded, &cp);

        // Wrong kind returns KindMismatch.
        prop_assert!(matches!(
            check_session_checkpoint("not.checkpoint", &cp),
            Err(CheckpointError::KindMismatch { .. })
        ), "expected KindMismatch");

        // Empty, oversized, and NFD purposes are refused.
        let mut empty_purpose = cp.clone();
        empty_purpose.header.purpose = String::new();
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &empty_purpose),
            Err(CheckpointError::Field(_))
        ));

        let mut too_long = cp.clone();
        too_long.header.purpose = "p".repeat(MAX_PURPOSE_BYTES + 1);
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &too_long),
            Err(CheckpointError::Field(_))
        ));

        let mut nfd_purpose = cp.clone();
        nfd_purpose.header.purpose = String::from("cafe\u{0301}");
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &nfd_purpose),
            Err(CheckpointError::Field(_))
        ));

        // Empty, duplicate, and > MAX_PARTICIPANTS sets are refused.
        let mut no_parts = cp.clone();
        no_parts.header.participants.clear();
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &no_parts),
            Err(CheckpointError::Field(_))
        ));

        let mut dup_parts = cp.clone();
        dup_parts.header.participants = vec![verifying_key(5), verifying_key(5)];
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &dup_parts),
            Err(CheckpointError::Field(_))
        ));

        let mut too_many_parts = cp.clone();
        too_many_parts.header.participants = (1u8..=u8::try_from(MAX_PARTICIPANTS + 1)
            .map_err(|err| TestCaseError::fail(format!("max_participants cast: {err}")))?)
            .map(verifying_key)
            .collect();
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &too_many_parts),
            Err(CheckpointError::Field(_))
        ));

        // Segment 0 with prev_checkpoint or reversed timestamps is refused.
        let mut seg0_with_prev = cp.clone();
        seg0_with_prev.segment.prev_checkpoint = Some(Hash::digest(b"unexpected-prev"));
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &seg0_with_prev),
            Err(CheckpointError::Field(_))
        ));

        let mut before_start = cp;
        before_start.segment.start_ms = started_ms - 1;
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &before_start),
            Err(CheckpointError::Field(_))
        ));
    }

    #[test]
    fn prop_replay_permutation_invariance_and_duplicate_idempotence(
        started_ms in 1_000u64..50_000u64,
        specs in prop::collection::vec((0u64..500u64, 0u64..200u64, 0u64..500u64, any::<bool>()), 1..10),
        rot in 0usize..10usize,
    ) {
        let header = make_header(String::from("collab"), started_ms, MacScope::PerParticipant);
        let owner = verifying_key(9);
        let chain = build_chain(&header, owner, &specs)?;

        let expected = replay_session(chain.clone())
            .map_err(|err| TestCaseError::fail(format!("in-order replay failed: {err}")))?;
        let expected_len = u64::try_from(specs.len())
            .map_err(|err| TestCaseError::fail(format!("len conversion: {err}")))?;
        let expected_frames: u64 = specs.iter().map(|s| s.0).sum();
        let expected_blobs = specs.iter().filter(|s| s.3).count();

        prop_assert_eq!(expected.segments, expected_len);
        prop_assert_eq!(expected.frames, expected_frames);
        prop_assert_eq!(expected.owner, owner);
        prop_assert_eq!(expected.audit_blobs.len(), expected_blobs);

        // Reverse + rotate + duplicate delivery must produce the exact same SessionReplay.
        let mut permuted = chain;
        permuted.reverse();
        let shift = rot % permuted.len();
        permuted.rotate_left(shift);
        let dup_sample = permuted[0].clone();
        permuted.push(dup_sample);

        let replayed = replay_session(permuted)
            .map_err(|err| TestCaseError::fail(format!("permuted replay failed: {err}")))?;
        prop_assert_eq!(replayed, expected);
    }

    #[test]
    fn prop_replay_rejects_empty_and_gaps(
        n in 2usize..8usize,
        drop_raw in 0usize..8usize,
    ) {
        prop_assert_eq!(replay_session(Vec::<CheckpointEvent>::new()), Err(ReplayError::Empty));

        let header = make_header(String::from("gap-test"), 1_000, MacScope::Shared);
        let specs: Vec<(u64, u64, u64, bool)> = (0..n).map(|_| (10, 5, 10, false)).collect();
        let mut chain = build_chain(&header, verifying_key(3), &specs)?;

        // Dropping any non-tail segment creates a detectable gap.
        let drop_idx = drop_raw % (n - 1);
        chain.remove(drop_idx);
        let expected_seq = u64::try_from(drop_idx)
            .map_err(|err| TestCaseError::fail(format!("drop_idx cast: {err}")))?;
        let found_seq = expected_seq + 1;
        prop_assert_eq!(
            replay_session(chain),
            Err(ReplayError::Gap {
                expected: expected_seq,
                found: found_seq,
            })
        );
    }

    #[test]
    fn prop_replay_rejects_fork_broken_link_and_out_of_order_time(
        n in 2usize..7usize,
        target_raw in 0usize..7usize,
    ) {
        let header = make_header(String::from("integrity-test"), 1_000, MacScope::Shared);
        let owner = verifying_key(4);
        let specs: Vec<(u64, u64, u64, bool)> = (0..n).map(|_| (25, 10, 50, false)).collect();
        let chain = build_chain(&header, owner, &specs)?;

        // Fork: duplicate segment_seq with a different event_id.
        let fork_idx = target_raw % n;
        let mut forked = chain.clone();
        let mut alt = forked[fork_idx].clone();
        alt.event_id = Hash::digest(b"forked-event-id");
        forked.push(alt);
        let fork_seq = u64::try_from(fork_idx)
            .map_err(|err| TestCaseError::fail(format!("fork_idx cast: {err}")))?;
        prop_assert!(matches!(
            replay_session(forked),
            Err(ReplayError::Fork { segment_seq, .. }) if segment_seq == fork_seq
        ), "expected Fork at the fork segment");

        // BrokenLink on segment k >= 1.
        let link_idx = 1 + (target_raw % (n - 1));
        let mut broken = chain.clone();
        let broken_id = broken[link_idx].event_id;
        broken[link_idx].checkpoint.segment.prev_checkpoint = Some(Hash::digest(b"wrong-prev"));
        prop_assert_eq!(
            replay_session(broken),
            Err(ReplayError::BrokenLink { event_id: broken_id })
        );

        // OutOfOrder: segment k >= 1 starts before segment k - 1 ended.
        let mut out_of_order = chain;
        let prev_end = out_of_order[link_idx - 1].checkpoint.segment.end_ms;
        let ooo_id = out_of_order[link_idx].event_id;
        out_of_order[link_idx].checkpoint.segment.start_ms = prev_end - 1;
        prop_assert_eq!(
            replay_session(out_of_order),
            Err(ReplayError::OutOfOrder { event_id: ooo_id })
        );
    }

    #[test]
    fn prop_replay_rejects_header_change_and_signer_change(
        n in 2usize..7usize,
        target_raw in 0usize..7usize,
    ) {
        let header = make_header(String::from("auth-test"), 2_000, MacScope::PerParticipant);
        let owner = verifying_key(6);
        let intruder = verifying_key(7);
        let specs: Vec<(u64, u64, u64, bool)> = (0..n).map(|_| (15, 5, 20, false)).collect();
        let chain = build_chain(&header, owner, &specs)?;

        let idx = 1 + (target_raw % (n - 1));
        let target_id = chain[idx].event_id;

        // Mutating header on a later segment yields HeaderChanged.
        let mut mutated_header = chain.clone();
        mutated_header[idx].checkpoint.header.purpose = String::from("tampered");
        prop_assert_eq!(
            replay_session(mutated_header),
            Err(ReplayError::HeaderChanged { event_id: target_id })
        );

        // Signing a later segment with a different key yields SignerChanged.
        let mut mutated_signer = chain;
        mutated_signer[idx].author = intruder;
        prop_assert_eq!(
            replay_session(mutated_signer),
            Err(ReplayError::SignerChanged { event_id: target_id })
        );
    }

    #[test]
    fn prop_replay_detects_frame_count_overflow(
        delta in 0u64..10_000u64,
    ) {
        let header = make_header(String::from("overflow-test"), 5_000, MacScope::Shared);
        let owner = verifying_key(8);

        // Exact u64::MAX sum succeeds.
        let exact_specs = [(u64::MAX - delta, 0, 10, false), (delta, 0, 10, false)];
        let exact_chain = build_chain(&header, owner, &exact_specs)?;
        let exact_replay = replay_session(exact_chain)
            .map_err(|err| TestCaseError::fail(format!("exact u64::MAX replay failed: {err}")))?;
        prop_assert_eq!(exact_replay.frames, u64::MAX);

        // Exceeding u64::MAX by 1 returns FrameCountOverflow.
        let overflow_specs = [(u64::MAX - delta, 0, 10, false), (delta + 1, 0, 10, false)];
        let overflow_chain = build_chain(&header, owner, &overflow_specs)?;
        prop_assert_eq!(
            replay_session(overflow_chain),
            Err(ReplayError::FrameCountOverflow)
        );
    }
}
