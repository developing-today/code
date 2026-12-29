//! Phase 12 Part 1 cross-module property-based tests for `session_checkpoint`,
//! `session_replay`, `fork_recovery`, and `replay_graph`.
//!
//! Refs #4405

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_store::fork_recovery::{
    ApplyDecision, ChainState, ForkProof, ForkRecovery, ManagerRemoval, RecoveryStep,
    ReenrolmentError,
};
use id_store::replay_graph::check_id;
use id_store::session_checkpoint::{
    CHECKPOINT_KIND, CheckpointError, CheckpointPolicy, MacScope, SegmentCheckpoint,
    SessionCheckpoint, SessionHeader, check_session_checkpoint, is_checkpoint_kind,
};
use id_store::session_replay::{CheckpointEvent, ReplayError, replay_session};
use p2panda_core::Hash;
use proptest::prelude::*;

fn hash(b: u8) -> Hash {
    Hash::from_bytes([b; 32])
}

proptest! {
    #[test]
    fn session_checkpoint_and_replay_validate_linear_chains(
        purpose in "[a-zA-Z0-9_-]{1,32}",
        key_seed in any::<[u8; 32]>(),
        started_ms in 1_000u64..100_000,
        seg0_events in 1u64..50,
        seg1_events in 1u64..50,
    ) {
        prop_assert!(is_checkpoint_kind(CHECKPOINT_KIND));
        prop_assert!(!is_checkpoint_kind("not.a.checkpoint"));
        let policy = CheckpointPolicy::default();
        prop_assert!(policy.event_limit > 0);
        prop_assert!(policy.interval_ms > 0);

        let signing = p2panda_core::SigningKey::from_bytes(&key_seed);
        let author = signing.verifying_key();
        let header = SessionHeader {
            session_id: hash(1),
            purpose,
            participants: vec![author],
            started_ms,
            nonce: hash(2),
            mac_key_commitment: hash(3),
            mac_scope: MacScope::Shared,
        };

        let cp0 = SessionCheckpoint {
            header: header.clone(),
            segment: SegmentCheckpoint {
                segment_seq: 0,
                prev_checkpoint: None,
                root: hash(10),
                event_count: seg0_events,
                start_ms: started_ms,
                end_ms: started_ms + 10,
                audit_blob: None,
            },
        };
        prop_assert!(check_session_checkpoint(CHECKPOINT_KIND, &cp0).is_ok());
        { let __pa = matches!(
            check_session_checkpoint("wrong.kind", &cp0),
            Err(CheckpointError::KindMismatch { .. })
        ); prop_assert!(__pa); };

        let ev0_id = hash(20);
        let ev1_id = hash(21);
        let cp1 = SessionCheckpoint {
            header: header.clone(),
            segment: SegmentCheckpoint {
                segment_seq: 1,
                prev_checkpoint: Some(ev0_id),
                root: hash(11),
                event_count: seg1_events,
                start_ms: started_ms + 11,
                end_ms: started_ms + 25,
                audit_blob: Some(hash(30)),
            },
        };
        prop_assert!(check_session_checkpoint(CHECKPOINT_KIND, &cp1).is_ok());

        let events = vec![
            CheckpointEvent { event_id: ev0_id, author, checkpoint: cp0 },
            CheckpointEvent { event_id: ev1_id, author, checkpoint: cp1 },
        ];
        let replayed = replay_session(events).unwrap();
        prop_assert_eq!(replayed.segments, 2);
        prop_assert_eq!(replayed.frames, seg0_events + seg1_events);
        prop_assert_eq!(replayed.head, ev1_id);
        prop_assert_eq!(replayed.audit_blobs, vec![hash(30)]);
        prop_assert_eq!(replay_session(Vec::new()), Err(ReplayError::Empty));
    }

    #[test]
    fn fork_recovery_freezes_after_fork_and_enforces_removal_then_new_key(
        fork_seq in 0u64..10_000,
        probe_seq in 0u64..10_000,
        forked_key in "[a-z0-9]{4,12}",
        suffix in "[a-z0-9]{1,6}",
    ) {
        let proof = ForkProof {
            chain_id: "chain-p12".to_owned(),
            device_key_id: forked_key.clone(),
            fork_seq,
            first_head: "head-a".to_owned(),
            second_head: "head-b".to_owned(),
        };
        let mut recovery = ForkRecovery::new("author-1", proof);
        let state = recovery.chain_state();
        prop_assert!(state.is_frozen());
        prop_assert!(!ChainState::Active.is_frozen());
        prop_assert_eq!(ChainState::Active.event_decision(probe_seq), ApplyDecision::Applied);

        if probe_seq <= fork_seq {
            prop_assert_eq!(state.event_decision(probe_seq), ApplyDecision::Applied);
        } else {
            prop_assert_eq!(
                state.event_decision(probe_seq),
                ApplyDecision::NotAppliedFrozen { fork_seq }
            );
        }

        // Cannot re-enrol before manager removal.
        prop_assert_eq!(recovery.step(), RecoveryStep::AwaitingRemoval);
        let new_key = format!("{forked_key}-{suffix}");
        prop_assert_eq!(
            recovery.record_reenrolment(&new_key),
            Err(ReenrolmentError::NotRemoved)
        );

        recovery.record_removal(ManagerRemoval {
            issued_by: "manager-1".to_owned(),
            reason: "equivocation".to_owned(),
        });
        prop_assert_eq!(recovery.step(), RecoveryStep::AwaitingReenrolment);

        // Re-enrolling the forked key is rejected.
        prop_assert_eq!(
            recovery.record_reenrolment(&forked_key),
            Err(ReenrolmentError::ForkedKey)
        );
        recovery.record_reenrolment(&new_key).unwrap();
        prop_assert_eq!(recovery.step(), RecoveryStep::Recovered);
        prop_assert_eq!(
            recovery.record_reenrolment("another-key"),
            Err(ReenrolmentError::AlreadyRecovered)
        );
    }

    #[test]
    fn replay_graph_check_id_accepts_lowercase_hex_and_rejects_uppercase_or_bad_len(
        raw in any::<[u8; 32]>(),
    ) {
        let lower = hex::encode(raw);
        prop_assert!(check_id(&lower).is_ok());

        let upper = lower.to_ascii_uppercase();
        if upper != lower {
            prop_assert!(check_id(&upper).is_err());
        }
        prop_assert!(check_id(&lower[..62]).is_err());
        { let __pa = check_id(&format!("{lower}00")).is_err(); prop_assert!(__pa); };
    }
}
