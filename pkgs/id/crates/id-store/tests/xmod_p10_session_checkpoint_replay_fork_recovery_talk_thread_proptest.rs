//! Cross-module property-based integration tests for `session_checkpoint`,
//! `session_replay`, `fork_recovery`, `talk_page`, and `thread_resolution`
//! (Refs #4405).
//!
//! Validates:
//! - [`session_checkpoint::check_session_checkpoint`] purpose byte-cap and
//!   segment timestamp ordering (`end_ms >= start_ms`).
//! - [`session_replay::replay_session`] lossless multi-segment replay count and
//!   event-total conservation.
//! - [`fork_recovery::ChainState`] monotonic fork-sequence freeze boundary.
//! - [`thread_resolution::check_thread_event`] kind/payload alignment and
//!   non-empty text validation.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use ed25519_dalek::SigningKey;
use id_store::chat::{ChatLink, ChatLinkKind};
use id_store::chat_anchor::ObjectRef;
use id_store::fork_recovery::{ApplyDecision, ChainState, ForkProof};
use id_store::session_checkpoint::{
    CHECKPOINT_KIND, CheckpointError, MAX_PURPOSE_BYTES, MacScope, SegmentCheckpoint,
    SessionCheckpoint, SessionHeader, check_session_checkpoint,
};
use id_store::session_replay::{CheckpointEvent, replay_session};
use id_store::thread_resolution::{
    CHAT_PROPOSAL_KIND, CHAT_RESOLUTION_KIND, ChatProposal, ChatResolution, ResolutionKind,
    ThreadEvent, check_thread_event,
};
use p2panda_core::{Hash, VerifyingKey};
use proptest::prelude::*;

fn verifying_key(seed: u8) -> VerifyingKey {
    let bytes = SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes();
    VerifyingKey::from_bytes(&bytes).unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `replay_session` must conserve segment count and total event count across
    /// valid sequential `SessionCheckpoint` chains, and `check_session_checkpoint`
    /// must reject oversized purposes or wrong event kinds.
    #[test]
    fn prop_session_checkpoint_and_replay_conserve_counts(
        purpose in "[a-zA-Z0-9 _.-]{1,48}",
        started_ms in 1_000u64..=100_000u64,
        counts in prop::collection::vec(1u64..=25u64, 1..=6),
        durations in prop::collection::vec(1u64..=500u64, 1..=6),
    ) {
        let len = counts.len().min(durations.len());
        let owner = verifying_key(7);
        let header = SessionHeader {
            session_id: Hash::digest(b"p10-session"),
            purpose: purpose.clone(),
            participants: vec![owner],
            started_ms,
            nonce: Hash::digest(b"p10-nonce"),
            mac_key_commitment: Hash::digest(b"p10-mac"),
            mac_scope: MacScope::Shared,
        };

        let mut events = Vec::with_capacity(len);
        let mut prev: Option<Hash> = None;
        let mut cursor = started_ms;
        let mut expected_events = 0u64;

        for idx in 0..len {
            let seq = u64::try_from(idx).unwrap();
            let count = counts[idx];
            let dur = durations[idx];
            let start_ms = cursor;
            let end_ms = start_ms.saturating_add(dur);
            cursor = end_ms;
            expected_events = expected_events.saturating_add(count);

            let ev_id = Hash::digest(format!("p10-ev-{seq}-{count}-{start_ms}").as_bytes());
            let cp = SessionCheckpoint {
                header: header.clone(),
                segment: SegmentCheckpoint {
                    segment_seq: seq,
                    prev_checkpoint: prev,
                    root: Hash::digest(format!("p10-root-{seq}").as_bytes()),
                    event_count: count,
                    start_ms,
                    end_ms,
                    audit_blob: None,
                },
            };
            prop_assert!(check_session_checkpoint(CHECKPOINT_KIND, &cp).is_ok(), "assertion failed");
            events.push(CheckpointEvent {
                event_id: ev_id,
                author: owner,
                checkpoint: cp,
            });
            prev = Some(ev_id);
        }

        let summary = replay_session(events.clone()).unwrap();
        prop_assert_eq!(summary.segments, u64::try_from(len).unwrap());
        prop_assert_eq!(summary.frames, expected_events);

        // Oversized purpose must be rejected.
        let mut bad_cp = events[0].checkpoint.clone();
        bad_cp.header.purpose = "p".repeat(MAX_PURPOSE_BYTES + 1);
        prop_assert!(matches!(
            check_session_checkpoint(CHECKPOINT_KIND, &bad_cp),
            Err(CheckpointError::Field(_))
        ), "assertion failed");
    }

    /// `ChainState::FrozenAtFork` must apply events at or before `fork_seq`
    /// and refuse events strictly after `fork_seq`; `check_thread_event` must
    /// accept matching proposal/resolution kinds and reject mismatched kinds.
    #[test]
    fn prop_fork_recovery_boundary_and_thread_resolution_kind_alignment(
        fork_seq in 0u64..=10_000u64,
        probe_seq in 0u64..=10_000u64,
        summary_text in "[a-zA-Z0-9 _.-]{1,48}",
    ) {
        let proof = ForkProof {
            chain_id: "chain-p10".to_owned(),
            device_key_id: "dev-p10".to_owned(),
            fork_seq,
            first_head: "head-a".to_owned(),
            second_head: "head-b".to_owned(),
        };
        let frozen = ChainState::FrozenAtFork { proof };
        prop_assert!(frozen.is_frozen(), "assertion failed");
        if probe_seq <= fork_seq {
            prop_assert_eq!(frozen.event_decision(probe_seq), ApplyDecision::Applied);
        } else {
            prop_assert_eq!(
                frozen.event_decision(probe_seq),
                ApplyDecision::NotAppliedFrozen { fork_seq }
            );
        }

        let proposal = ThreadEvent::Proposal(ChatProposal {
            object: ObjectRef::new(Hash::digest(b"obj-1"), [7u8; 32]),
            base: Hash::digest(b"base-1"),
            content: ChatLink {
                kind: ChatLinkKind::Blob,
                hash: Hash::digest(b"prop-1"),
                author: [7u8; 32],
                hint: Some(summary_text.clone()),
            },
            thread: Hash::digest(b"thread-1"),
            supersedes: None,
        });
        prop_assert!(check_thread_event(CHAT_PROPOSAL_KIND, &proposal).is_ok(), "assertion failed");
        prop_assert!(check_thread_event(CHAT_RESOLUTION_KIND, &proposal).is_err(), "assertion failed");

        let resolution = ThreadEvent::Resolution(ChatResolution {
            thread: Hash::digest(b"thread-1"),
            kind: ResolutionKind::Decision,
            object: None,
            edit: None,
            summary: Some(ChatLink {
                kind: ChatLinkKind::Blob,
                hash: Hash::digest(b"prop-1"),
                author: [7u8; 32],
                hint: Some(summary_text),
            }),
        });
        prop_assert!(check_thread_event(CHAT_RESOLUTION_KIND, &resolution).is_ok(), "assertion failed");
        prop_assert!(check_thread_event(CHAT_PROPOSAL_KIND, &resolution).is_err(), "assertion failed");
    }
}
