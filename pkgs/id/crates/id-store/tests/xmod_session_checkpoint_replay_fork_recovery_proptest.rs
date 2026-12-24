//! Cross-module property-based integration tests covering `session_checkpoint`,
//! `session_replay`, `replay_graph`, and `fork_recovery`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use base64::{Engine as _, engine::general_purpose::STANDARD};
use ed25519_dalek::{Signer as _, SigningKey};
use p2panda_core::Hash;
use proptest::prelude::*;
use serde::Serialize;
use tempfile::tempdir;

use id_store::fork_recovery::{
    ApplyDecision, ForkProof, ForkRecovery, ManagerRemoval, RecoveryStep, ReenrolmentError,
};
use id_store::replay_graph::{ReplayGraph, Trust, check_id};
use id_store::session_checkpoint::{
    CHECKPOINT_KIND, CheckpointError, MacScope, SegmentCheckpoint, SessionCheckpoint,
    SessionHeader, check_session_checkpoint,
};
use id_store::session_replay::{CheckpointEvent, ReplayError, replay_session};

fn make_hash(tag: u8, seq: u64) -> Hash {
    let mut buf = [0u8; 32];
    buf[0] = tag;
    buf[1..9].copy_from_slice(&seq.to_le_bytes());
    Hash::from_bytes(buf)
}

fn make_signed_replay_envelope(
    signing_key: &SigningKey,
    kind: &str,
    previous: Option<String>,
    payload_bytes: &[u8],
) -> Vec<u8> {
    let issuer = hex::encode(signing_key.verifying_key().to_bytes());
    let payload = STANDARD.encode(payload_bytes);

    #[derive(Serialize)]
    struct Message<'a> {
        schema: &'a str,
        namespace: &'a str,
        kind: &'a str,
        previous: &'a Option<String>,
        issuer: &'a str,
        payload: &'a str,
    }

    let body = Message {
        schema: "id.replay.public/v1",
        namespace: "public/replays",
        kind,
        previous: &previous,
        issuer: &issuer,
        payload: &payload,
    };
    let sig = signing_key.sign(&serde_json::to_vec(&body).unwrap());
    let signature = hex::encode(sig.to_bytes());

    #[derive(Serialize)]
    struct Envelope<'a> {
        schema: &'a str,
        namespace: &'a str,
        kind: &'a str,
        previous: &'a Option<String>,
        issuer: Option<&'a str>,
        payload: &'a str,
        signature: Option<&'a str>,
    }

    serde_json::to_vec(&Envelope {
        schema: "id.replay.public/v1",
        namespace: "public/replays",
        kind,
        previous: &previous,
        issuer: Some(&issuer),
        payload: &payload,
        signature: Some(&signature),
    })
    .unwrap()
}

fn make_unsigned_replay_envelope(kind: &str, payload_bytes: &[u8]) -> Vec<u8> {
    let payload = STANDARD.encode(payload_bytes);

    #[derive(Serialize)]
    struct Envelope<'a> {
        schema: &'a str,
        namespace: &'a str,
        kind: &'a str,
        previous: Option<&'a str>,
        issuer: Option<&'a str>,
        payload: &'a str,
        signature: Option<&'a str>,
    }

    serde_json::to_vec(&Envelope {
        schema: "id.replay.public/v1",
        namespace: "public/replays",
        kind,
        previous: None,
        issuer: None,
        payload: &payload,
        signature: None,
    })
    .unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_session_checkpoint_and_replay_permutation_invariance(
        purpose in "[a-z0-9_-]{1,40}",
        started_ms in 1_000u64..100_000,
        seg_specs in prop::collection::vec((0u64..500, 0u64..200, 0u64..200, any::<bool>()), 1..6),
        shared_scope in any::<bool>(),
    ) {
        let owner = SigningKey::from_bytes(&[7u8; 32]).verifying_key();
        let peer = SigningKey::from_bytes(&[8u8; 32]).verifying_key();
        let header = SessionHeader {
            session_id: make_hash(1, started_ms),
            purpose,
            participants: vec![owner, peer],
            started_ms,
            nonce: make_hash(2, started_ms),
            mac_key_commitment: make_hash(3, started_ms),
            mac_scope: if shared_scope { MacScope::Shared } else { MacScope::PerParticipant },
        };

        let mut events = Vec::with_capacity(seg_specs.len());
        let mut cursor_ms = started_ms;
        let mut prev_id: Option<Hash> = None;
        let mut total_frames: u64 = 0;
        let mut expected_blobs = Vec::new();

        for (idx, (count, gap_ms, dur_ms, has_blob)) in seg_specs.iter().enumerate() {
            let seq = idx as u64;
            let start_ms = cursor_ms.saturating_add(*gap_ms);
            let end_ms = start_ms.saturating_add(*dur_ms);
            cursor_ms = end_ms;
            total_frames = total_frames.saturating_add(*count);
            let audit_blob = has_blob.then(|| make_hash(9, seq));
            if let Some(blob) = audit_blob {
                expected_blobs.push(blob);
            }
            let event_id = make_hash(4, seq);
            let cp = SessionCheckpoint {
                header: header.clone(),
                segment: SegmentCheckpoint {
                    segment_seq: seq,
                    prev_checkpoint: prev_id,
                    root: make_hash(5, seq),
                    event_count: *count,
                    start_ms,
                    end_ms,
                    audit_blob,
                },
            };
            prop_assert!(check_session_checkpoint(CHECKPOINT_KIND, &cp).is_ok(), "assertion failed");
            prop_assert!(matches!(
                check_session_checkpoint("wrong.kind", &cp),
                Err(CheckpointError::KindMismatch { .. })
            ), "assertion failed");
            events.push(CheckpointEvent {
                event_id,
                author: owner,
                checkpoint: cp,
            });
            prev_id = Some(event_id);
        }

        let replay_fwd = replay_session(events.clone()).unwrap();
        let mut reversed_with_dup = events.clone();
        reversed_with_dup.reverse();
        reversed_with_dup.push(events[0].clone());
        let replay_rev = replay_session(reversed_with_dup).unwrap();

        prop_assert_eq!(&replay_fwd, &replay_rev);
        prop_assert_eq!(replay_fwd.segments, seg_specs.len() as u64);
        prop_assert_eq!(replay_fwd.frames, total_frames);
        prop_assert_eq!(replay_fwd.owner, owner);
        prop_assert_eq!(replay_fwd.head, prev_id.unwrap());
        prop_assert_eq!(replay_fwd.audit_blobs, expected_blobs);
    }

    #[test]
    fn prop_session_replay_fork_bridges_to_fork_recovery_freeze_and_reenrol(
        started_ms in 1_000u64..100_000,
        probe_seq in 0u64..10,
        manager in "[a-z]{3,10}",
        reason in "[a-z ]{3,20}",
        new_key_suffix in "[a-z0-9]{4,12}",
    ) {
        let owner = SigningKey::from_bytes(&[7u8; 32]).verifying_key();
        let header = SessionHeader {
            session_id: make_hash(10, started_ms),
            purpose: "fork-audit".into(),
            participants: vec![owner],
            started_ms,
            nonce: make_hash(11, started_ms),
            mac_key_commitment: make_hash(12, started_ms),
            mac_scope: MacScope::PerParticipant,
        };
        let e0_id = make_hash(20, 0);
        let e1a_id = make_hash(21, 1);
        let e1b_id = make_hash(22, 1);

        let e0 = CheckpointEvent {
            event_id: e0_id,
            author: owner,
            checkpoint: SessionCheckpoint {
                header: header.clone(),
                segment: SegmentCheckpoint {
                    segment_seq: 0,
                    prev_checkpoint: None,
                    root: make_hash(30, 0),
                    event_count: 5,
                    start_ms: started_ms,
                    end_ms: started_ms + 10,
                    audit_blob: None,
                },
            },
        };
        let e1a = CheckpointEvent {
            event_id: e1a_id,
            author: owner,
            checkpoint: SessionCheckpoint {
                header: header.clone(),
                segment: SegmentCheckpoint {
                    segment_seq: 1,
                    prev_checkpoint: Some(e0_id),
                    root: make_hash(31, 1),
                    event_count: 3,
                    start_ms: started_ms + 10,
                    end_ms: started_ms + 20,
                    audit_blob: None,
                },
            },
        };
        let e1b = CheckpointEvent {
            event_id: e1b_id,
            author: owner,
            checkpoint: SessionCheckpoint {
                header,
                segment: SegmentCheckpoint {
                    segment_seq: 1,
                    prev_checkpoint: Some(e0_id),
                    root: make_hash(32, 1),
                    event_count: 4,
                    start_ms: started_ms + 10,
                    end_ms: started_ms + 25,
                    audit_blob: None,
                },
            },
        };

        let err = replay_session([e0, e1a, e1b]).unwrap_err();
        let ReplayError::Fork {
            segment_seq,
            first,
            second,
        } = err
        else {
            prop_assert!(false, "expected ReplayError::Fork, got {err:?}");
            unreachable!();
        };
        prop_assert_eq!(segment_seq, 1);
        prop_assert_ne!(first, second);

        let forked_key_id = owner.to_hex();
        let proof = ForkProof {
            chain_id: make_hash(10, started_ms).to_hex(),
            device_key_id: forked_key_id.clone(),
            fork_seq: segment_seq,
            first_head: first.to_hex(),
            second_head: second.to_hex(),
        };
        let mut recovery = ForkRecovery::new("author-1", proof);
        prop_assert_eq!(recovery.step(), RecoveryStep::AwaitingRemoval);

        let state = recovery.chain_state();
        prop_assert!(state.is_frozen(), "assertion failed");
        if probe_seq <= segment_seq {
            prop_assert_eq!(state.event_decision(probe_seq), ApplyDecision::Applied);
        } else {
            prop_assert_eq!(
                state.event_decision(probe_seq),
                ApplyDecision::NotAppliedFrozen { fork_seq: segment_seq }
            );
        }

        // Re-enrolment before manager removal fails closed.
        let new_key_id = format!("new-key-{new_key_suffix}");
        prop_assert_eq!(
            recovery.record_reenrolment(new_key_id.clone()),
            Err(ReenrolmentError::NotRemoved)
        );

        recovery.record_removal(ManagerRemoval {
            issued_by: manager,
            reason,
        });
        prop_assert_eq!(recovery.step(), RecoveryStep::AwaitingReenrolment);

        // Re-enrolment under the forked key is always rejected.
        prop_assert_eq!(
            recovery.record_reenrolment(forked_key_id),
            Err(ReenrolmentError::ForkedKey)
        );

        // Re-enrolment under a fresh key completes recovery and round-trips through JSON.
        prop_assert_eq!(recovery.record_reenrolment(new_key_id), Ok(()));
        prop_assert_eq!(recovery.step(), RecoveryStep::Recovered);
        prop_assert_eq!(
            recovery.record_reenrolment("another-key"),
            Err(ReenrolmentError::AlreadyRecovered)
        );

        let json = serde_json::to_string(&recovery).unwrap();
        let decoded: ForkRecovery = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(decoded, recovery);
    }

    #[test]
    fn prop_replay_graph_pinned_vs_unsigned_quarantine_and_reopen(
        seed in any::<[u8; 32]>(),
        root_payload in prop::collection::vec(any::<u8>(), 1..64),
        child_payload in prop::collection::vec(any::<u8>(), 1..64),
        unsigned_payload in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let dir = tempdir().unwrap();
        let signing_key = SigningKey::from_bytes(&seed);
        let issuer_hex = hex::encode(signing_key.verifying_key().to_bytes());

        let root_bytes = make_signed_replay_envelope(&signing_key, "run", None, &root_payload);
        let unsigned_bytes = make_unsigned_replay_envelope("artifact", &unsigned_payload);

        let graph = ReplayGraph::open(dir.path(), std::slice::from_ref(&issuer_hex)).unwrap();
        let root_ev = graph.put(&root_bytes, None).unwrap();
        prop_assert_eq!(root_ev.trust, Trust::Pinned);
        prop_assert!(check_id(&root_ev.id).is_ok(), "assertion failed");

        let child_bytes = make_signed_replay_envelope(
            &signing_key,
            "receipt",
            Some(root_ev.id.clone()),
            &child_payload,
        );
        let child_ev = graph.put(&child_bytes, None).unwrap();
        prop_assert_eq!(child_ev.trust, Trust::Pinned);

        let unsigned_ev = graph.put(&unsigned_bytes, None).unwrap();
        prop_assert_eq!(unsigned_ev.trust, Trust::Unsigned);

        // Unsigned entry is quarantined from default reads/pages, visible only when opted in.
        prop_assert!(graph.get(&unsigned_ev.id, false).is_err(), "assertion failed");
        let (_, raw_unsigned) = graph.get(&unsigned_ev.id, true).unwrap();
        prop_assert_eq!(raw_unsigned, unsigned_bytes);

        let pinned_page = graph.page(None, false).unwrap();
        prop_assert!(pinned_page.contains(&root_ev.id), "assertion failed");
        prop_assert!(pinned_page.contains(&child_ev.id), "assertion failed");
        prop_assert!(!pinned_page.contains(&unsigned_ev.id), "assertion failed");

        prop_assert!(graph.predecessor(&root_ev.id).unwrap().is_none(), "assertion failed");
        prop_assert!(graph.predecessor(&child_ev.id).unwrap().is_some(), "assertion failed");
        drop(graph);

        // Reopen rebuilds identical trust projections from canonical persisted bytes.
        let reopened = ReplayGraph::open(dir.path(), &[issuer_hex]).unwrap();
        prop_assert!(reopened.contains(&root_ev.id).unwrap(), "assertion failed");
        prop_assert!(reopened.contains(&child_ev.id).unwrap(), "assertion failed");
        prop_assert!(reopened.contains(&unsigned_ev.id).unwrap(), "assertion failed");
        prop_assert!(reopened.predecessor(&child_ev.id).unwrap().is_some(), "assertion failed");
        prop_assert!(reopened.get(&unsigned_ev.id, false).is_err(), "assertion failed");
    }
}
