//! Cross-module property-based tests for `session_checkpoint`,
//! `session_replay`, and `fork_recovery` (Refs #4405).

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use ed25519_dalek::SigningKey;
use id_store::fork_recovery::{
    ApplyDecision, ChainState, ForkProof, ForkRecovery, ManagerRemoval, RecoveryStep,
    ReenrolmentError,
};
use id_store::session_checkpoint::{
    CHECKPOINT_KIND, CheckpointError, MAX_PARTICIPANTS, MAX_PURPOSE_BYTES, MacScope,
    SegmentCheckpoint, SessionCheckpoint, SessionHeader, check_session_checkpoint,
};
use id_store::session_replay::{CheckpointEvent, ReplayError, replay_session};
use p2panda_core::{Hash, VerifyingKey};
use proptest::prelude::*;

fn verifying_key(seed: u8) -> VerifyingKey {
    let bytes = SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes();
    VerifyingKey::from_bytes(&bytes).unwrap()
}

fn make_header(purpose: String, started_ms: u64, participant_seeds: &[u8]) -> SessionHeader {
    SessionHeader {
        session_id: Hash::digest(b"session-id"),
        purpose,
        participants: participant_seeds
            .iter()
            .copied()
            .map(verifying_key)
            .collect(),
        started_ms,
        nonce: Hash::digest(b"session-nonce"),
        mac_key_commitment: Hash::digest(b"mac-commit"),
        mac_scope: MacScope::Shared,
    }
}

fn make_valid_chain(
    header: &SessionHeader,
    owner: VerifyingKey,
    frame_counts: &[u64],
    durations: &[u64],
) -> Vec<CheckpointEvent> {
    let mut events = Vec::with_capacity(frame_counts.len());
    let mut prev: Option<Hash> = None;
    let mut cursor_ms = header.started_ms;

    for (idx, (&count, &dur)) in frame_counts.iter().zip(durations.iter()).enumerate() {
        let seq = u64::try_from(idx).unwrap();
        let start_ms = cursor_ms;
        let end_ms = start_ms.saturating_add(dur);
        cursor_ms = end_ms;

        let id_input = format!("ev-{seq}-{count}-{start_ms}-{end_ms}");
        let event_id = Hash::digest(id_input.as_bytes());
        let checkpoint = SessionCheckpoint {
            header: header.clone(),
            segment: SegmentCheckpoint {
                segment_seq: seq,
                prev_checkpoint: prev,
                root: Hash::digest(format!("root-{seq}").as_bytes()),
                event_count: count,
                start_ms,
                end_ms,
                audit_blob: Some(Hash::digest(format!("blob-{seq}").as_bytes())),
            },
        };
        events.push(CheckpointEvent {
            event_id,
            author: owner,
            checkpoint,
        });
        prev = Some(event_id);
    }

    events
}

proptest! {
    #[test]
    fn prop_replay_session_is_permutation_and_duplicate_invariant(
        purpose in "[a-zA-Z0-9_-]{1,32}",
        started_ms in 0u64..=100_000,
        frame_counts in prop::collection::vec(0u64..=5_000, 1..=8),
        durations in prop::collection::vec(0u64..=1_000, 1..=8),
    ) {
        let len = frame_counts.len().min(durations.len());
        let counts = &frame_counts[..len];
        let durs = &durations[..len];

        let header = make_header(purpose, started_ms, &[1, 2]);
        let owner = verifying_key(1);
        let chain = make_valid_chain(&header, owner, counts, durs);

        for ev in &chain {
            check_session_checkpoint(CHECKPOINT_KIND, &ev.checkpoint).unwrap();
        }

        let forward = replay_session(chain.clone()).unwrap();

        let mut reversed_with_dups = chain.clone();
        reversed_with_dups.reverse();
        reversed_with_dups.push(chain[0].clone());
        let replayed = replay_session(reversed_with_dups).unwrap();

        prop_assert_eq!(&forward, &replayed);
        prop_assert_eq!(forward.segments, u64::try_from(len).unwrap());
        prop_assert_eq!(forward.frames, counts.iter().copied().sum::<u64>());
        prop_assert_eq!(forward.head, chain.last().unwrap().event_id);
        prop_assert_eq!(forward.audit_blobs.len(), len);
    }

    #[test]
    fn prop_replay_fork_triggers_frozen_chain_and_enforces_recovery_lifecycle(
        fork_idx in 0usize..=4,
        probe_seq in 0u64..=12,
        new_key_suffix in "[a-z0-9]{1,12}",
    ) {
        let len = fork_idx + 1;
        let counts = vec![10u64; len];
        let durs = vec![5u64; len];
        let header = make_header("live-room".to_owned(), 100, &[3]);
        let owner = verifying_key(3);
        let mut chain = make_valid_chain(&header, owner, &counts, &durs);

        let mut forked = chain[fork_idx].clone();
        forked.event_id = Hash::digest(b"conflicting-fork-head");
        chain.push(forked);

        let err = replay_session(chain).unwrap_err();
        let (segment_seq, first, second) = match err {
            ReplayError::Fork {
                segment_seq,
                first,
                second,
            } => (segment_seq, first, second),
            other => {
                prop_assert!(false, "expected Fork, got {other:?}");
                return Ok(());
            }
        };
        prop_assert_eq!(segment_seq, u64::try_from(fork_idx).unwrap());
        prop_assert_ne!(first, second);

        let forked_key = "device-key-forked".to_owned();
        let proof = ForkProof {
            chain_id: "session-chain-1".to_owned(),
            device_key_id: forked_key.clone(),
            fork_seq: segment_seq,
            first_head: first.to_hex(),
            second_head: second.to_hex(),
        };

        let mut recovery = ForkRecovery::new("author-1", proof);
        prop_assert_eq!(recovery.step(), RecoveryStep::AwaitingRemoval);

        let state = recovery.chain_state();
        prop_assert!(state.is_frozen());
        if probe_seq <= segment_seq {
            prop_assert_eq!(state.event_decision(probe_seq), ApplyDecision::Applied);
        } else {
            prop_assert_eq!(
                state.event_decision(probe_seq),
                ApplyDecision::NotAppliedFrozen {
                    fork_seq: segment_seq,
                }
            );
        }
        prop_assert_eq!(ChainState::Active.event_decision(probe_seq), ApplyDecision::Applied);

        prop_assert_eq!(
            recovery.record_reenrolment("device-key-new"),
            Err(ReenrolmentError::NotRemoved)
        );

        recovery.record_removal(ManagerRemoval {
            issued_by: "manager-1".to_owned(),
            reason: "session checkpoint fork".to_owned(),
        });
        prop_assert_eq!(recovery.step(), RecoveryStep::AwaitingReenrolment);

        prop_assert_eq!(
            recovery.record_reenrolment(forked_key),
            Err(ReenrolmentError::ForkedKey)
        );

        let replacement = format!("device-key-new-{new_key_suffix}");
        recovery.record_reenrolment(replacement.clone()).unwrap();
        prop_assert_eq!(recovery.step(), RecoveryStep::Recovered);
        prop_assert_eq!(
            recovery.record_reenrolment("device-key-another"),
            Err(ReenrolmentError::AlreadyRecovered)
        );

        let json = serde_json::to_string(&recovery).unwrap();
        let decoded: ForkRecovery = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(decoded, recovery);
    }

    #[test]
    fn prop_session_checkpoint_rejects_oversized_purpose_and_participant_bounds(
        extra_bytes in 1usize..=64,
        started_ms in 10u64..=10_000,
    ) {
        let too_long = "a".repeat(MAX_PURPOSE_BYTES + extra_bytes);
        let cp_long = SessionCheckpoint {
            header: make_header(too_long, started_ms, &[1]),
            segment: SegmentCheckpoint {
                segment_seq: 0,
                prev_checkpoint: None,
                root: Hash::digest(b"r0"),
                event_count: 1,
                start_ms: started_ms,
                end_ms: started_ms,
                audit_blob: None,
            },
        };
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &cp_long),
            Err(CheckpointError::Field(_))
        ));

        let too_many: Vec<u8> = (1u8..=u8::try_from(MAX_PARTICIPANTS + 1).unwrap()).collect();
        let cp_many = SessionCheckpoint {
            header: make_header("valid".to_owned(), started_ms, &too_many),
            segment: SegmentCheckpoint {
                segment_seq: 0,
                prev_checkpoint: None,
                root: Hash::digest(b"r1"),
                event_count: 1,
                start_ms: started_ms,
                end_ms: started_ms,
                audit_blob: None,
            },
        };
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &cp_many),
            Err(CheckpointError::Field(_))
        ));
    }
}
