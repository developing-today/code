//! Cross-module boundary and adversarial property-based tests for
//! `session_checkpoint`, `session_replay`, and `fork_recovery` (Refs #4405).
//!
//! Covers:
//! - `CheckpointPolicy` thresholds, NFC purpose/participant length limits,
//!   and `SegmentCheckpoint` saturating duration & audit-blob helpers
//! - `replay_session` input-order invariance, verbatim-duplicate idempotence,
//!   and segment-ordered `audit_blobs` collection
//! - Adversarial `ReplayError` discrimination (`Empty`, `Gap`, `HeaderChanged`,
//!   `SignerChanged`, `BrokenLink`, `OutOfOrder`, `FrameCountOverflow`)
//! - End-to-end fork detection in `replay_session` bridged into `ForkProof`,
//!   `ChainState::event_decision`, and `ForkRecovery` state-machine invariants
//! - JSON serde round-trips for `SessionCheckpoint` and `ForkRecovery`

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use ed25519_dalek::SigningKey;
use id_store::fork_recovery::{
    ApplyDecision, ChainState, ForkProof, ForkRecovery, ManagerRemoval, RecoveryStep,
    ReenrolmentError,
};
use id_store::session_checkpoint::{
    CHECKPOINT_KIND, CheckpointError, CheckpointPolicy, DEFAULT_CHECKPOINT_EVENT_LIMIT,
    DEFAULT_CHECKPOINT_INTERVAL_MS, MAX_PARTICIPANTS, MAX_PURPOSE_BYTES, MacScope,
    SegmentCheckpoint, SessionCheckpoint, SessionHeader, check_session_checkpoint,
    is_checkpoint_kind,
};
use id_store::session_replay::{CheckpointEvent, ReplayError, replay_session};
use p2panda_core::{Hash, VerifyingKey};
use proptest::prelude::*;

fn try_verifying_key(seed: u8) -> Result<VerifyingKey, String> {
    let bytes = SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes();
    VerifyingKey::from_bytes(&bytes).map_err(|err| format!("{err:?}"))
}

fn make_header(
    purpose: String,
    started_ms: u64,
    participant_seeds: &[u8],
    mac_scope: MacScope,
) -> Result<SessionHeader, String> {
    let mut participants = Vec::with_capacity(participant_seeds.len());
    for &seed in participant_seeds {
        participants.push(try_verifying_key(seed)?);
    }
    Ok(SessionHeader {
        session_id: Hash::digest(b"session-boundary-id"),
        purpose,
        participants,
        started_ms,
        nonce: Hash::digest(b"session-boundary-nonce"),
        mac_key_commitment: Hash::digest(b"session-boundary-mac"),
        mac_scope,
    })
}

fn make_chain(
    header: &SessionHeader,
    owner: VerifyingKey,
    specs: &[(u64, u64, bool)],
) -> Vec<CheckpointEvent> {
    let mut events = Vec::with_capacity(specs.len());
    let mut prev: Option<Hash> = None;
    let mut cursor_ms = header.started_ms;

    for (idx, &(count, dur, has_blob)) in specs.iter().enumerate() {
        let seq = idx as u64;
        let start_ms = cursor_ms;
        let end_ms = start_ms.saturating_add(dur);
        let root = Hash::digest(&seq.to_le_bytes());
        let audit_blob = if has_blob {
            Some(Hash::digest(&[0xA5, idx as u8]))
        } else {
            None
        };
        let event_id = Hash::digest(&[0x5A, idx as u8, (count & 0xFF) as u8]);
        events.push(CheckpointEvent {
            event_id,
            author: owner,
            checkpoint: SessionCheckpoint {
                header: header.clone(),
                segment: SegmentCheckpoint {
                    segment_seq: seq,
                    prev_checkpoint: prev,
                    root,
                    event_count: count,
                    start_ms,
                    end_ms,
                    audit_blob,
                },
            },
        });
        prev = Some(event_id);
        cursor_ms = end_ms;
    }

    events
}

proptest! {
    #[test]
    fn prop_session_checkpoint_policy_nfc_and_participant_boundaries(
        event_limit in 1u64..10_000,
        interval_ms in 1u64..60_000,
        event_count in 0u64..10_000,
        elapsed_ms in 0u64..60_000,
        started_ms in 0u64..1_000_000,
        other_kind in "[a-z]{1,6}\\.[a-z]{1,6}",
        has_blob in any::<bool>(),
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
        prop_assert!(policy.is_due(event_limit, 0));
        prop_assert!(policy.is_due(0, interval_ms));
        prop_assert!(!policy.is_due(event_limit - 1, interval_ms - 1));

        // Exact purpose byte limit and NFC checks.
        let max_purpose = "p".repeat(MAX_PURPOSE_BYTES);
        let over_purpose = "p".repeat(MAX_PURPOSE_BYTES + 1);
        let max_seeds: Vec<u8> = (0..MAX_PARTICIPANTS).map(|i| i as u8).collect();
        let over_seeds: Vec<u8> = (0..=MAX_PARTICIPANTS).map(|i| i as u8).collect();

        let header_ok = match make_header(max_purpose, started_ms, &max_seeds, MacScope::Shared) {
            Ok(h) => h,
            Err(e) => {
                prop_assert!(false, "failed to construct header: {e}");
                return Ok(());
            }
        };
        prop_assert_eq!(header_ok.participant_count(), MAX_PARTICIPANTS);

        let seg_ok = SegmentCheckpoint {
            segment_seq: 0,
            prev_checkpoint: None,
            root: Hash::digest(b"root-0"),
            event_count: 1,
            start_ms: started_ms,
            end_ms: started_ms.saturating_add(50),
            audit_blob: if has_blob {
                Some(Hash::digest(b"blob-0"))
            } else {
                None
            },
        };
        prop_assert_eq!(seg_ok.duration_ms(), 50);
        prop_assert_eq!(seg_ok.has_audit_blob(), has_blob);

        let cp_ok = SessionCheckpoint {
            header: header_ok.clone(),
            segment: seg_ok.clone(),
        };
        prop_assert!(is_checkpoint_kind(CHECKPOINT_KIND));
        prop_assert!(check_session_checkpoint(CHECKPOINT_KIND, &cp_ok).is_ok());

        if other_kind != CHECKPOINT_KIND {
            prop_assert!(!is_checkpoint_kind(&other_kind));
            { let __pa = matches!(
                check_session_checkpoint(&other_kind, &cp_ok),
                Err(CheckpointError::KindMismatch { .. })
            ); prop_assert!(__pa); };
        }

        // Over-length purpose rejected.
        let mut cp_over_purpose = cp_ok.clone();
        cp_over_purpose.header.purpose = over_purpose;
        { let __pa = matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &cp_over_purpose),
            Err(CheckpointError::Field(_))
        ); prop_assert!(__pa); };

        // Non-NFC (NFD) purpose rejected; NFC accepted.
        let mut cp_nfd = cp_ok.clone();
        cp_nfd.header.purpose = String::from("cafe\u{0301}");
        { let __pa = matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &cp_nfd),
            Err(CheckpointError::Field(_))
        ); prop_assert!(__pa); };
        let mut cp_nfc = cp_ok.clone();
        cp_nfc.header.purpose = String::from("caf\u{00e9}");
        prop_assert!(check_session_checkpoint(CHECKPOINT_KIND, &cp_nfc).is_ok());

        // Over-limit participants and duplicate participants rejected.
        if let Ok(over_header) =
            make_header(String::from("ok"), started_ms, &over_seeds, MacScope::PerParticipant)
        {
            let cp_over_part = SessionCheckpoint {
                header: over_header,
                segment: seg_ok.clone(),
            };
            { let __pa = matches!(
                check_session_checkpoint(CHECKPOINT_KIND, &cp_over_part),
                Err(CheckpointError::Field(_))
            ); prop_assert!(__pa); };
        }
        if let Ok(dup_header) =
            make_header(String::from("ok"), started_ms, &[7, 7], MacScope::Shared)
        {
            let cp_dup = SessionCheckpoint {
                header: dup_header,
                segment: seg_ok.clone(),
            };
            { let __pa = matches!(
                check_session_checkpoint(CHECKPOINT_KIND, &cp_dup),
                Err(CheckpointError::Field(_))
            ); prop_assert!(__pa); };
        }

        // Backwards timestamps saturate duration_ms at 0 and fail validation.
        if started_ms > 0 {
            let mut cp_backwards = cp_ok;
            cp_backwards.segment.start_ms = started_ms + 10;
            cp_backwards.segment.end_ms = started_ms + 5;
            prop_assert_eq!(cp_backwards.segment.duration_ms(), 0);
            { let __pa = matches!(
                check_session_checkpoint(CHECKPOINT_KIND, &cp_backwards),
                Err(CheckpointError::Field(_))
            ); prop_assert!(__pa); };
        }
    }

    #[test]
    fn prop_session_replay_order_invariance_idempotence_and_audit_blob_order(
        started_ms in 100u64..100_000,
        specs in prop::collection::vec((0u64..500, 0u64..500, any::<bool>()), 1..12),
    ) {
        let header = match make_header(String::from("replay-test"), started_ms, &[1, 2], MacScope::Shared) {
            Ok(h) => h,
            Err(e) => {
                prop_assert!(false, "header error: {e}");
                return Ok(());
            }
        };
        let owner = match try_verifying_key(1) {
            Ok(k) => k,
            Err(e) => {
                prop_assert!(false, "owner key error: {e}");
                return Ok(());
            }
        };

        let chain = make_chain(&header, owner, &specs);
        let expected_frames: u64 = specs.iter().map(|(c, _, _)| *c).sum();
        let expected_blobs: Vec<Hash> = chain
            .iter()
            .filter_map(|ev| ev.checkpoint.segment.audit_blob)
            .collect();

        let forward = replay_session(chain.clone());
        prop_assert!(forward.is_ok());

        let mut reversed_with_dups = chain.clone();
        reversed_with_dups.reverse();
        if let Some(first) = chain.first() {
            reversed_with_dups.push(first.clone());
        }
        if let Some(last) = chain.last() {
            reversed_with_dups.push(last.clone());
        }

        let replayed = replay_session(reversed_with_dups);
        prop_assert_eq!(&forward, &replayed);

        if let Ok(summary) = forward {
            prop_assert_eq!(summary.segments, chain.len() as u64);
            prop_assert_eq!(summary.frames, expected_frames);
            prop_assert_eq!(summary.audit_blobs, expected_blobs);
            prop_assert_eq!(summary.owner, owner);
            if let Some(last) = chain.last() {
                prop_assert_eq!(summary.head, last.event_id);
                prop_assert_eq!(summary.last_frame_ms, last.checkpoint.segment.end_ms);
            }
        }
    }

    #[test]
    fn prop_session_replay_adversarial_error_variants_and_frame_overflow(
        started_ms in 1_000u64..50_000,
        dur0 in 1u64..1_000,
        dur1 in 1u64..1_000,
        overflow_extra in 1u64..1_000,
    ) {
        prop_assert_eq!(replay_session(Vec::new()), Err(ReplayError::Empty));

        let header = match make_header(String::from("adv-test"), started_ms, &[3, 4], MacScope::PerParticipant) {
            Ok(h) => h,
            Err(e) => {
                prop_assert!(false, "header error: {e}");
                return Ok(());
            }
        };
        let owner = match try_verifying_key(3) {
            Ok(k) => k,
            Err(e) => {
                prop_assert!(false, "owner key error: {e}");
                return Ok(());
            }
        };
        let other_signer = match try_verifying_key(4) {
            Ok(k) => k,
            Err(e) => {
                prop_assert!(false, "other signer error: {e}");
                return Ok(());
            }
        };

        let base = make_chain(&header, owner, &[(10, dur0, false), (20, dur1, true), (30, 5, false)]);

        // Missing segment 0 -> Gap { expected: 0, found: 1 }.
        prop_assert_eq!(
            replay_session(vec![base[1].clone()]),
            Err(ReplayError::Gap {
                expected: 0,
                found: 1
            })
        );

        // Missing interior segment 1 -> Gap { expected: 1, found: 2 }.
        prop_assert_eq!(
            replay_session(vec![base[0].clone(), base[2].clone()]),
            Err(ReplayError::Gap {
                expected: 1,
                found: 2
            })
        );

        // HeaderChanged on segment 1.
        let mut changed_hdr = base.clone();
        changed_hdr[1].checkpoint.header.purpose = String::from("tampered-purpose");
        prop_assert_eq!(
            replay_session(changed_hdr),
            Err(ReplayError::HeaderChanged {
                event_id: base[1].event_id
            })
        );

        // SignerChanged on segment 1.
        let mut changed_signer = base.clone();
        changed_signer[1].author = other_signer;
        prop_assert_eq!(
            replay_session(changed_signer),
            Err(ReplayError::SignerChanged {
                event_id: base[1].event_id
            })
        );

        // BrokenLink on segment 1.
        let mut broken_link = base.clone();
        broken_link[1].checkpoint.segment.prev_checkpoint = Some(Hash::digest(b"wrong-prev"));
        prop_assert_eq!(
            replay_session(broken_link),
            Err(ReplayError::BrokenLink {
                event_id: base[1].event_id
            })
        );

        // OutOfOrder on segment 1 (starts before segment 0 ended, while still >= started_ms).
        let mut out_of_order = base.clone();
        out_of_order[1].checkpoint.segment.start_ms = started_ms;
        out_of_order[1].checkpoint.segment.end_ms = started_ms + dur0 + dur1;
        prop_assert_eq!(
            replay_session(out_of_order),
            Err(ReplayError::OutOfOrder {
                event_id: base[1].event_id
            })
        );

        // FrameCountOverflow across segment 0 + segment 1.
        let mut overflow_chain = vec![base[0].clone(), base[1].clone()];
        overflow_chain[0].checkpoint.segment.event_count = u64::MAX;
        overflow_chain[1].checkpoint.segment.event_count = overflow_extra;
        prop_assert_eq!(
            replay_session(overflow_chain),
            Err(ReplayError::FrameCountOverflow)
        );
    }

    #[test]
    fn prop_session_replay_fork_bridges_to_fork_recovery_freeze_and_reenrolment(
        started_ms in 100u64..10_000,
        chain_len in 2usize..8,
        fork_pick in 0usize..8,
        probe_seq in 0u64..20,
        new_key in "[a-z0-9]{4,12}",
    ) {
        let header = match make_header(String::from("fork-bridge"), started_ms, &[5], MacScope::Shared) {
            Ok(h) => h,
            Err(e) => {
                prop_assert!(false, "header error: {e}");
                return Ok(());
            }
        };
        let owner = match try_verifying_key(5) {
            Ok(k) => k,
            Err(e) => {
                prop_assert!(false, "owner key error: {e}");
                return Ok(());
            }
        };

        let specs: Vec<(u64, u64, bool)> = (0..chain_len).map(|i| ((i as u64) + 1, 10, false)).collect();
        let mut events = make_chain(&header, owner, &specs);
        let fork_idx = fork_pick % chain_len;
        let mut forked_ev = events[fork_idx].clone();
        forked_ev.event_id = Hash::digest(&[0xFF, fork_idx as u8]);
        forked_ev.checkpoint.segment.root = Hash::digest(&[0xEE, fork_idx as u8]);
        events.push(forked_ev);

        let fork_err = replay_session(events);
        match fork_err {
            Err(ReplayError::Fork {
                segment_seq,
                first,
                second,
            }) => {
                prop_assert_eq!(segment_seq, fork_idx as u64);
                prop_assert_ne!(first, second);

                let forked_key_id = String::from("dev-key-forked");
                let proof = ForkProof {
                    chain_id: header.session_id.to_hex(),
                    device_key_id: forked_key_id.clone(),
                    fork_seq: segment_seq,
                    first_head: first.to_hex(),
                    second_head: second.to_hex(),
                };

                let mut recovery = ForkRecovery::new("author-5", proof);
                prop_assert_eq!(recovery.step(), RecoveryStep::AwaitingRemoval);

                let state = recovery.chain_state();
                prop_assert!(state.is_frozen());
                prop_assert!(!ChainState::Active.is_frozen());
                prop_assert_eq!(ChainState::Active.event_decision(probe_seq), ApplyDecision::Applied);

                if probe_seq <= segment_seq {
                    prop_assert_eq!(state.event_decision(probe_seq), ApplyDecision::Applied);
                } else {
                    prop_assert_eq!(
                        state.event_decision(probe_seq),
                        ApplyDecision::NotAppliedFrozen {
                            fork_seq: segment_seq
                        }
                    );
                }

                // Re-enrolment before removal is refused.
                prop_assert_eq!(
                    recovery.record_reenrolment("fresh-key"),
                    Err(ReenrolmentError::NotRemoved)
                );

                // Manager removal advances to AwaitingReenrolment.
                recovery.record_removal(ManagerRemoval {
                    issued_by: String::from("manager-1"),
                    reason: String::from("fork proof verified"),
                });
                prop_assert_eq!(recovery.step(), RecoveryStep::AwaitingReenrolment);

                // Re-enrolment under the forked key is refused.
                prop_assert_eq!(
                    recovery.record_reenrolment(forked_key_id.clone()),
                    Err(ReenrolmentError::ForkedKey)
                );

                // Distinct fresh key succeeds and locks recovery.
                let fresh = if new_key == forked_key_id {
                    String::from("dev-key-replacement")
                } else {
                    new_key
                };
                prop_assert_eq!(recovery.record_reenrolment(fresh), Ok(()));
                prop_assert_eq!(recovery.step(), RecoveryStep::Recovered);
                prop_assert_eq!(
                    recovery.record_reenrolment("another-key"),
                    Err(ReenrolmentError::AlreadyRecovered)
                );
            }
            other => {
                prop_assert!(false, "expected ReplayError::Fork, got {other:?}");
            }
        }
    }

    #[test]
    fn prop_session_checkpoint_and_fork_recovery_serde_roundtrip(
        purpose in "[a-zA-Z0-9 _-]{1,40}",
        started_ms in 0u64..1_000_000,
        dur in 0u64..10_000,
        use_per_participant in any::<bool>(),
        has_blob in any::<bool>(),
        fork_seq in 0u64..500,
    ) {
        let scope = if use_per_participant {
            MacScope::PerParticipant
        } else {
            MacScope::Shared
        };
        let header = match make_header(purpose, started_ms, &[9, 10], scope) {
            Ok(h) => h,
            Err(e) => {
                prop_assert!(false, "header error: {e}");
                return Ok(());
            }
        };
        let cp = SessionCheckpoint {
            header,
            segment: SegmentCheckpoint {
                segment_seq: 0,
                prev_checkpoint: None,
                root: Hash::digest(b"serde-root"),
                event_count: 42,
                start_ms: started_ms,
                end_ms: started_ms.saturating_add(dur),
                audit_blob: if has_blob {
                    Some(Hash::digest(b"serde-blob"))
                } else {
                    None
                },
            },
        };
        let cp_json = serde_json::to_string(&cp);
        prop_assert!(cp_json.is_ok());
        if let Ok(text) = cp_json {
            let decoded: Result<SessionCheckpoint, _> = serde_json::from_str(&text);
            prop_assert_eq!(decoded.ok(), Some(cp));
        }

        let proof = ForkProof {
            chain_id: String::from("chain-serde"),
            device_key_id: String::from("key-old"),
            fork_seq,
            first_head: String::from("head-a"),
            second_head: String::from("head-b"),
        };
        let mut rec = ForkRecovery::new("author-serde", proof);

        // AwaitingRemoval omits optional fields in JSON.
        let v0 = serde_json::to_value(&rec);
        prop_assert!(v0.is_ok());
        if let Ok(val) = v0 {
            prop_assert!(val.get("removal").is_none());
            prop_assert!(val.get("reenrolment").is_none());
        }

        // Recovered round-trips cleanly.
        rec.record_removal(ManagerRemoval {
            issued_by: String::from("mgr"),
            reason: String::from("fork"),
        });
        prop_assert_eq!(rec.record_reenrolment("key-new"), Ok(()));
        let rec_json = serde_json::to_string(&rec);
        prop_assert!(rec_json.is_ok());
        if let Ok(text) = rec_json {
            let decoded: Result<ForkRecovery, _> = serde_json::from_str(&text);
            prop_assert_eq!(decoded.ok(), Some(rec));
        }
    }
}
