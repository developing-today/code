//! Property-based tests for `safety_transparency`, `world_blob_authorization`,
//! and `capture_bridge` (`Refs #20785`).

use ed25519_dalek::SigningKey;
use id_core::content_id::raw_content_id;
use id_core::graph::journal::{
    JournalCheckpointPolicy, JournalGenesis, JournalMode, JournalScope, OpenedJournalGenesis,
    WriterSetSpec,
};
use id_core::signed_envelope::LogicalGraphId;
use id_worlds::capture_bridge::{
    CaptureConfig, CaptureRing, MAX_FRAME_BYTES, MAX_VERIFY_BATCH_SEGMENTS, ReplayCursor,
    SegmentSealer, genesis_state,
};
use id_worlds::safety_review_queue::ClosureLog;
use id_worlds::safety_transparency::{
    ReadAuthority, TRANSPARENCY_SCHEMA_VERSION, TransparencyError, ViewLimits, ViewRequest, replay,
};
use id_worlds::world::{JournalEntry, MAX_JOURNAL_VERSION};
use id_worlds::world_blob_authorization::WorldBlobAccessDenied;
use proptest::prelude::*;

struct SingleReader(String);

impl ReadAuthority for SingleReader {
    fn may_read(&self, reader: &str) -> bool {
        self.0 == reader
    }
}

fn make_genesis(
    seed: u8,
    session_id: &str,
) -> Result<(SigningKey, OpenedJournalGenesis), TestCaseError> {
    let writer = SigningKey::from_bytes(&[seed; 32]);
    let writer_set = WriterSetSpec {
        epoch: 0,
        writers: std::iter::once(writer.verifying_key().to_bytes()).collect(),
    };
    let genesis = JournalGenesis {
        scope: JournalScope::Session {
            session_id: session_id.to_owned(),
        },
        mode: JournalMode::StrictChain,
        app_module_hash: raw_content_id(b"sim"),
        initial_writer_set: writer_set,
        checkpoint_policy: JournalCheckpointPolicy {
            max_entries: 8,
            quorum_m: 1,
            witness_keys: std::iter::once(writer.verifying_key().to_bytes()).collect(),
        },
    }
    .sign(LogicalGraphId::new([seed; 32]), "ctx", "writer", &writer)
    .map_err(|e| TestCaseError::fail(format!("genesis sign failed: {e}")))?;
    Ok((writer, genesis))
}

proptest! {
    #[test]
    fn transparency_replay_enforces_authority_and_indexes_revocation_hash(
        world_id in "[a-z][a-z0-9_-]{1,14}",
        owner in "[a-z][a-z0-9_-]{1,10}",
        stranger_suffix in "[a-z0-9]{1,6}",
        participant_id in 1_u64..100_000_u64,
        revoked_at in 1_700_000_000_000_u64..1_900_000_000_000_u64,
    ) {
        let stranger = format!("{owner}-{stranger_suffix}");
        let entries = [
            JournalEntry::Created {
                world_id: world_id.clone(),
                version: MAX_JOURNAL_VERSION,
            },
            JournalEntry::Revoked {
                participant_id,
                by: None,
                revoked_at: Some(revoked_at),
            },
        ];
        let mut journal = Vec::new();
        for e in &entries {
            let bytes = serde_json::to_vec(e)
                .map_err(|err| TestCaseError::fail(format!("serialize entry failed: {err}")))?;
            journal.extend(bytes);
            journal.push(b'\n');
        }

        let auth = SingleReader(owner.clone());
        let closures = ClosureLog::new();

        let denied_req = ViewRequest {
            world_id: &world_id,
            reader: &stranger,
            limits: ViewLimits::default(),
        };
        prop_assert!(matches!(
            replay(journal.as_slice(), &closures, &denied_req, &auth),
            Err(TransparencyError::NotAuthorized)
        ));

        let ok_req = ViewRequest {
            world_id: &world_id,
            reader: &owner,
            limits: ViewLimits::default(),
        };
        let view = replay(journal.as_slice(), &closures, &ok_req, &auth)
            .map_err(|e| TestCaseError::fail(format!("replay failed: {e}")))?;
        prop_assert_eq!(view.schema_version, TRANSPARENCY_SCHEMA_VERSION);
        prop_assert_eq!(view.world_actions.total, 1);
        let first_hash = view.world_actions.entries[0].action_hash().to_owned();
        prop_assert!(view.find(&first_hash).is_some());
    }

    #[test]
    fn transparency_replay_handles_empty_actions_journal(
        world_id in "[a-z][a-z0-9_-]{1,14}",
        owner in "[a-z][a-z0-9_-]{1,10}",
    ) {
        let entry = JournalEntry::Created {
            world_id: world_id.clone(),
            version: MAX_JOURNAL_VERSION,
        };
        let mut journal = serde_json::to_vec(&entry)
            .map_err(|e| TestCaseError::fail(format!("serialize failed: {e}")))?;
        journal.push(b'\n');

        let auth = SingleReader(owner.clone());
        let closures = ClosureLog::new();
        let req = ViewRequest {
            world_id: &world_id,
            reader: &owner,
            limits: ViewLimits::default(),
        };
        let view = replay(journal.as_slice(), &closures, &req, &auth)
            .map_err(|e| TestCaseError::fail(format!("replay failed: {e}")))?;
        prop_assert_eq!(view.world_actions.total, 0);
        prop_assert!(view.world_actions.entries.is_empty());
    }

    #[test]
    fn world_blob_access_denied_is_uniform_copy_and_display(
        _dummy in any::<u8>(),
    ) {
        let err = WorldBlobAccessDenied;
        let copy = err;
        prop_assert_eq!(err, copy);
        prop_assert_eq!(err.to_string(), "world blob access denied");
    }

    #[test]
    fn capture_bridge_seals_and_replays_frames_losslessly(
        seed in any::<u8>(),
        frames in proptest::collection::vec(proptest::collection::vec(any::<u8>(), 1..64), 1..12),
    ) {
        let dir = tempfile::tempdir()
            .map_err(|e| TestCaseError::fail(format!("tempdir failed: {e}")))?;
        let (writer, genesis) = make_genesis(seed, "cap-prop")?;
        let writer_set = WriterSetSpec {
            epoch: 0,
            writers: std::iter::once(writer.verifying_key().to_bytes()).collect(),
        };
        let mut sealer = SegmentSealer::new(
            LogicalGraphId::new([seed; 32]),
            genesis.id,
            JournalMode::StrictChain,
            writer_set,
            writer,
        );
        let config = CaptureConfig {
            seal_every_frames: 64,
            seal_every_ms: 60_000,
        };
        let mut ring = CaptureRing::create(
            dir.path().join("ring"),
            [seed; 32],
            config,
            1,
            genesis_state(&genesis.id),
        )
        .map_err(|e| TestCaseError::fail(format!("ring create failed: {e}")))?;

        for (i, f) in frames.iter().enumerate() {
            let seq = ring
                .append(f, (i as u64).saturating_mul(10))
                .map_err(|e| TestCaseError::fail(format!("append failed: {e}")))?;
            prop_assert_eq!(seq, (i as u64).saturating_add(1));
        }
        ring.flush()
            .map_err(|e| TestCaseError::fail(format!("flush failed: {e}")))?;
        let seg = ring
            .seal(&mut sealer)
            .map_err(|e| TestCaseError::fail(format!("seal failed: {e}")))?;

        let mut cursor = ReplayCursor::new(&genesis.id);
        let out = cursor
            .apply(&seg.entry, &seg.blob, &seg.bytes)
            .map_err(|e| TestCaseError::fail(format!("replay apply failed: {e}")))?;
        prop_assert_eq!(out.frames, frames);
    }

    #[test]
    fn capture_bridge_constants_and_tampered_bytes_fail_closed(
        seed in any::<u8>(),
        payload in proptest::collection::vec(any::<u8>(), 4..48),
    ) {
        prop_assert!(MAX_FRAME_BYTES > 0);
        prop_assert_eq!(MAX_VERIFY_BATCH_SEGMENTS, 8);

        let dir = tempfile::tempdir()
            .map_err(|e| TestCaseError::fail(format!("tempdir failed: {e}")))?;
        let (writer, genesis) = make_genesis(seed, "cap-tamper")?;
        let writer_set = WriterSetSpec {
            epoch: 0,
            writers: std::iter::once(writer.verifying_key().to_bytes()).collect(),
        };
        let mut sealer = SegmentSealer::new(
            LogicalGraphId::new([seed; 32]),
            genesis.id,
            JournalMode::StrictChain,
            writer_set,
            writer,
        );
        let mut ring = CaptureRing::create(
            dir.path().join("ring"),
            [seed; 32],
            CaptureConfig {
                seal_every_frames: 16,
                seal_every_ms: 60_000,
            },
            1,
            genesis_state(&genesis.id),
        )
        .map_err(|e| TestCaseError::fail(format!("ring create failed: {e}")))?;

        let _ = ring
            .append(&payload, 1)
            .map_err(|e| TestCaseError::fail(format!("append failed: {e}")))?;
        let mut seg = ring
            .seal(&mut sealer)
            .map_err(|e| TestCaseError::fail(format!("seal failed: {e}")))?;

        if let Some(first) = seg.bytes.first_mut() {
            *first ^= 0xFF;
        }
        let mut cursor = ReplayCursor::new(&genesis.id);
        prop_assert!(cursor.apply(&seg.entry, &seg.blob, &seg.bytes).is_err());
    }
}
