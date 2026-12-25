#![allow(clippy::expect_used, clippy::unwrap_used)]

//! Cross-module property-based tests for `safety_transparency`,
//! `world_blob_authorization`, and `capture_bridge` (`Refs #20785`).
//!
//! Covers `action_hash` domain separation and determinism, `replay`
//! `ReadAuthority` gating and `ViewLimits`, `capture_bridge` hash-chain
//! sensitivity, `CaptureRing` create/append/recover round-trips, and
//! `resolve_world_blob_authorization` fail-closed refusal.

use std::io::Cursor;
use std::sync::Arc;

use id_core::content_id::raw_content_id;
use id_core::graph::journal::JournalId;
use id_worlds::capture_bridge::{
    CaptureConfig, CaptureRing, MAX_FRAME_BYTES, ReplayCursor, advance_state, genesis_state,
};
use id_worlds::safety_review_queue::{ClosureDecision, ClosureLog};
use id_worlds::safety_transparency::{
    ACTION_HASH_DOMAIN, ReadAuthority, TRANSPARENCY_SCHEMA_VERSION, TransparencyAction,
    TransparencyError, ViewLimits, ViewRequest, WorldActor, action_hash, replay,
};
use id_worlds::world::{
    JoinCapability, JournalEntry, MAX_JOURNAL_VERSION, WorldCore, WorldHandle, WorldLimits,
};
use id_worlds::world_blob_authorization::{
    WorldBlobAccessDenied, resolve_world_blob_authorization,
};
use id_worlds::world_hub::{HubLimits, OpenFuture, WorldHub, WorldOpener};
use id_worlds::world_session::WorldService;
use proptest::prelude::*;
use tempfile::TempDir;

struct ExactReader(String);

impl ReadAuthority for ExactReader {
    fn may_read(&self, reader: &str) -> bool {
        self.0 == reader
    }
}

struct StubOpener {
    partition: Option<&'static str>,
    service: WorldService,
}

impl WorldOpener for StubOpener {
    fn open<'a>(&'a self, name: &'a str, _create: bool) -> OpenFuture<'a> {
        let matched = name == "alias";
        let svc = self.service.clone();
        Box::pin(async move { Ok(matched.then_some(svc)) })
    }

    fn exists(&self, name: &str) -> bool {
        name == "alias"
    }

    fn list(&self) -> Vec<String> {
        vec!["alias".to_owned()]
    }

    fn durable(&self) -> bool {
        false
    }

    fn partition(&self) -> Option<&str> {
        self.partition
    }
}

proptest! {
    #[test]
    fn transparency_action_hash_is_deterministic_and_sensitive(
        journal_line in 1_u64..10_000_u64,
        participant_id in 1_u64..10_000_u64,
        mod_id in 1_u64..10_000_u64,
        at_ms in prop::option::of(1_u64..1_000_000_u64),
        report_id in "[a-z0-9-]{4,20}",
    ) {
        prop_assert!(!ACTION_HASH_DOMAIN.is_empty());
        let a1 = TransparencyAction::ParticipantRevoked {
            journal_line,
            participant_id,
            by: WorldActor::Moderator {
                participant_id: mod_id,
            },
            at_ms,
        };
        let a2 = TransparencyAction::ParticipantRevoked {
            journal_line,
            participant_id: participant_id.saturating_add(1),
            by: WorldActor::Moderator {
                participant_id: mod_id,
            },
            at_ms,
        };
        let h1 = action_hash(&a1);
        let h1_repeat = action_hash(&a1);
        let h2 = action_hash(&a2);
        prop_assert_eq!(&h1, &h1_repeat);
        prop_assert_eq!(h1.len(), 64);
        prop_assert!(h1.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        prop_assert_ne!(&h1, &h2);

        let closed = TransparencyAction::ReportClosed {
            sequence: journal_line,
            report_id,
            moderator: "ab".repeat(32),
            decision: ClosureDecision::Actioned,
            at_ms: at_ms.unwrap_or(1),
        };
        let hc = action_hash(&closed);
        prop_assert_eq!(hc.len(), 64);
        prop_assert_ne!(&h1, &hc);
    }

    #[test]
    fn transparency_replay_enforces_read_authority_and_empty_view_schema(
        world_id in "[a-z][a-z0-9-]{2,16}",
        allowed_reader in "[a-z][a-z0-9-]{2,12}",
        other_reader in "[a-z][a-z0-9-]{2,12}",
        max_entries in 1_usize..64_usize,
    ) {
        prop_assume!(allowed_reader != other_reader);
        let auth = ExactReader(allowed_reader.clone());
        let mut journal_bytes = serde_json::to_vec(&JournalEntry::Created {
            world_id: world_id.clone(),
            version: MAX_JOURNAL_VERSION,
        })
        .expect("journal header serializes");
        journal_bytes.push(b'\n');
        let closures = ClosureLog::new();

        let denied_req = ViewRequest {
            world_id: &world_id,
            reader: &other_reader,
            limits: ViewLimits {
                max_entries,
                ..ViewLimits::default()
            },
        };
        let denied = replay(Cursor::new(journal_bytes.clone()), &closures, &denied_req, &auth);
        prop_assert!(matches!(denied, Err(TransparencyError::NotAuthorized)));

        let ok_req = ViewRequest {
            world_id: &world_id,
            reader: &allowed_reader,
            limits: ViewLimits {
                max_entries,
                ..ViewLimits::default()
            },
        };
        let view = replay(Cursor::new(journal_bytes.clone()), &closures, &ok_req, &auth)
            .map_err(|e| TestCaseError::fail(format!("empty replay failed: {e}")))?;
        prop_assert_eq!(view.schema_version, TRANSPARENCY_SCHEMA_VERSION);
        prop_assert_eq!(view.world_id.as_str(), world_id.as_str());
        prop_assert_eq!(view.world_actions.total, 0);
        prop_assert_eq!(view.report_closures.total, 0);
        prop_assert_eq!(view.appeal_decisions.total, 0);
        prop_assert!(!view.journal_torn_tail);
        prop_assert!(view.entries().next().is_none());
        prop_assert!(view.find("deadbeef").is_none());
    }

    #[test]
    fn capture_bridge_state_chain_is_deterministic_and_cursor_aligned(
        id_a in any::<[u8; 32]>(),
        id_b in any::<[u8; 32]>(),
        frames in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..64), 1..12),
        start_seq in 0_u64..1000_u64,
    ) {
        prop_assume!(id_a != id_b);
        let jid_a = JournalId::from_content_id(raw_content_id(&id_a));
        let jid_b = JournalId::from_content_id(raw_content_id(&id_b));

        let g_a = genesis_state(&jid_a);
        let g_b = genesis_state(&jid_b);
        prop_assert_ne!(g_a, g_b);

        let mut folded = g_a;
        for (i, frame) in frames.iter().enumerate() {
            let seq = start_seq.saturating_add(i as u64);
            let next = advance_state(&folded, seq, frame);
            let next_alt_seq = advance_state(&folded, seq.saturating_add(1), frame);
            prop_assert_ne!(next, next_alt_seq);
            folded = next;
        }

        let cursor = ReplayCursor::resume(start_seq.saturating_add(frames.len() as u64), folded);
        prop_assert_eq!(cursor.next_seq(), start_seq.saturating_add(frames.len() as u64));
        prop_assert_eq!(cursor.state(), folded);
    }

    #[test]
    fn capture_ring_create_append_should_seal_and_recover_roundtrip(
        id_bytes in any::<[u8; 32]>(),
        frames in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..64), 1..10),
        seal_every in 1_u32..8_u32,
        base_ms in 1000_u64..100_000_u64,
    ) {
        let dir = TempDir::new()
            .map_err(|e| TestCaseError::fail(format!("tempdir failed: {e}")))?;
        let ring_path = dir.path().join("capture.ring");
        let jid = JournalId::from_content_id(raw_content_id(&id_bytes));
        let config = CaptureConfig {
            seal_every_frames: seal_every,
            seal_every_ms: 5_000,
        };
        let g = genesis_state(&jid);

        let mut ring = CaptureRing::create(&ring_path, [7u8; 32], config, 0, g)
            .map_err(|e| TestCaseError::fail(format!("create failed: {e}")))?;
        let mut expected_state = g;
        for (i, frame) in frames.iter().enumerate() {
            let seq = ring
                .append(frame, base_ms.saturating_add(i as u64))
                .map_err(|e| TestCaseError::fail(format!("append failed: {e}")))?;
            prop_assert_eq!(seq, i as u64);
            expected_state = advance_state(&expected_state, seq, frame);
        }
        ring.flush()
            .map_err(|e| TestCaseError::fail(format!("flush failed: {e}")))?;

        let should_by_count = (frames.len() as u32) >= seal_every;
        prop_assert_eq!(ring.should_seal(base_ms), should_by_count);
        prop_assert_eq!(ring.next_seq(), frames.len() as u64);
        prop_assert_eq!(ring.state(), expected_state);
        prop_assert_eq!(ring.pending().len(), frames.len());

        // Oversized frame must be refused without mutating state.
        let oversized = vec![0_u8; MAX_FRAME_BYTES + 1];
        prop_assert!(ring.append(&oversized, base_ms).is_err());
        prop_assert_eq!(ring.next_seq(), frames.len() as u64);
        prop_assert_eq!(ring.state(), expected_state);

        drop(ring);
        let (recovered, recovery) = CaptureRing::recover(&ring_path, [7u8; 32], config, 0)
            .map_err(|e| TestCaseError::fail(format!("recover failed: {e}")))?;
        prop_assert_eq!(recovery.frames_recovered, frames.len() as u32);
        prop_assert_eq!(recovery.torn_bytes_dropped, 0);
        prop_assert_eq!(recovered.next_seq(), frames.len() as u64);
        prop_assert_eq!(recovered.state(), expected_state);
        prop_assert_eq!(recovered.pending(), frames.as_slice());
    }

    #[test]
    fn world_blob_authorization_uniformly_denies_missing_caller(
        world_name in "[a-z][a-z0-9-]{1,16}",
        cap_secret in "[a-z0-9]{8,24}",
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| TestCaseError::fail(format!("tokio runtime failed: {e}")))?;

        let result = rt.block_on(async {
            let core = WorldCore::new("immutable-world-id", WorldLimits::default())
                .map_err(|e| format!("WorldCore::new failed: {e}"))?;
            let world = WorldHandle::spawn(core);
            let opener = Arc::new(StubOpener {
                partition: Some("us"),
                service: WorldService::new(world, Some("admin".to_owned())),
            });
            let hub = WorldHub::new(
                opener,
                Some("admin".to_owned()),
                "alias",
                HubLimits::default(),
            );
            let cap = JoinCapability::from_wire(cap_secret);
            Ok::<_, String>(resolve_world_blob_authorization(&hub, None, &world_name, cap).await)
        });

        let auth_res = result.map_err(TestCaseError::fail)?;
        prop_assert_eq!(auth_res, Err(WorldBlobAccessDenied));
        prop_assert_eq!(WorldBlobAccessDenied.to_string(), "world blob access denied");
    }
}
