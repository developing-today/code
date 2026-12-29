//! Property-based integration tests for `id_worlds::world::DurableReceiver`
//! (`pkgs/id/crates/id-worlds/src/world/replication_receiver.rs`).
//!
//! Exercises local disk durability, session lifecycle guards, pinned-source
//! signature rejection, and corrupt-replica detection with zero network I/O.

use ed25519_dalek::SigningKey;
use id_worlds::world::{
    DurableReceiver, JOURNAL_VERSION, JournalEntry, MAX_JOURNAL_VERSION, REPLICA_JOURNAL_FILE,
    ReceiverError, ReceiverProgress, ReplicationEnvelope, SESSION_NONCE_BYTES,
    SignedReplicationEnvelope, frame_digest, journal_entry_line,
};
use proptest::prelude::*;
use tempfile::TempDir;

fn make_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn source_bytes(key: &SigningKey) -> [u8; 32] {
    *key.verifying_key().as_bytes()
}

fn arb_world_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{2,16}"
}

fn valid_journal_bytes(world_id: &str, version: u32, extra_caps: &[String]) -> Vec<u8> {
    let mut out = journal_entry_line(&JournalEntry::Created {
        world_id: world_id.to_owned(),
        version,
    });
    for cap in extra_caps {
        out.extend_from_slice(&journal_entry_line(&JournalEntry::CapsGranted {
            granted: vec![cap.clone()],
        }));
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// Opening an empty directory yields no committed cursor, no header
    /// version, inactive session, empty journal bytes, and refuses frames
    /// until a session begins; `begin_incremental_session` fails with
    /// `NoCommittedBase`.
    #[test]
    fn empty_receiver_lifecycle_and_no_session_guards(
        world_id in arb_world_id(),
        key_seed in any::<u8>(),
        nonce in any::<[u8; SESSION_NONCE_BYTES]>(),
        junk_frame in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let dir = TempDir::new()
            .map_err(|err| TestCaseError::fail(format!("TempDir::new: {err}")))?;
        let source = source_bytes(&make_key(key_seed));
        let mut rx = DurableReceiver::open(dir.path(), &world_id, source)
            .map_err(|err| TestCaseError::fail(format!("DurableReceiver::open: {err}")))?;

        prop_assert_eq!(rx.committed_cursor(), None);
        prop_assert_eq!(rx.header_version(), None);
        prop_assert!(!rx.session_active());
        prop_assert_eq!(rx.journal_path(), dir.path().join(REPLICA_JOURNAL_FILE));

        let initial_bytes = rx
            .read_journal()
            .map_err(|err| TestCaseError::fail(format!("read_journal: {err}")))?;
        prop_assert!(initial_bytes.is_empty());

        // Offering any frame before `begin_session` must return `NoSession`.
        prop_assert!(matches!(
            rx.accept_frame(&junk_frame),
            Err(ReceiverError::NoSession)
        ));

        // Incremental session without a committed snapshot must return `NoCommittedBase`.
        prop_assert!(matches!(
            rx.begin_incremental_session(nonce),
            Err(ReceiverError::NoCommittedBase)
        ));

        rx.begin_session(nonce);
        prop_assert!(rx.session_active());
        rx.abort_session();
        prop_assert!(!rx.session_active());
    }

    /// Committing a valid signed single-frame snapshot + terminal batch
    /// persists the exact journal bytes to disk, advances `committed_cursor`,
    /// survives a fresh `DurableReceiver::open` restart, and allows
    /// `begin_incremental_session`.
    #[test]
    fn signed_snapshot_commit_persists_across_reopen(
        world_id in arb_world_id(),
        key_seed in any::<u8>(),
        nonce in any::<[u8; SESSION_NONCE_BYTES]>(),
        next_nonce in any::<[u8; SESSION_NONCE_BYTES]>(),
        caps in prop::collection::vec("[a-z]{3,10}", 0..=4),
    ) {
        let dir = TempDir::new()
            .map_err(|err| TestCaseError::fail(format!("TempDir::new: {err}")))?;
        let key = make_key(key_seed);
        let source = source_bytes(&key);
        let payload = valid_journal_bytes(&world_id, JOURNAL_VERSION, &caps);

        let mut rx = DurableReceiver::open(dir.path(), &world_id, source)
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;
        rx.begin_session(nonce);

        // Current envelope contract: a snapshot frame only stages; a
        // chained terminal frame (prev_frame_digest = frame_digest of the
        // snapshot wire bytes) commits the batch.
        let snap_env = ReplicationEnvelope::snapshot(
            &world_id,
            source,
            JOURNAL_VERSION,
            nonce,
            [0_u8; 32],
            payload.clone(),
        )
        .map_err(|err| TestCaseError::fail(format!("build snapshot envelope: {err}")))?;
        let snap_cursor_after = snap_env.cursor_after;
        let snap_wire = SignedReplicationEnvelope::sign(snap_env, &key)
            .ok_or_else(|| TestCaseError::fail("sign snapshot returned None"))?
            .encode_frame()
            .map_err(|err| TestCaseError::fail(format!("encode snapshot: {err}")))?;
        let staged = rx
            .accept_frame(&snap_wire)
            .map_err(|err| TestCaseError::fail(format!("accept snapshot frame: {err}")))?;
        prop_assert!(matches!(staged, ReceiverProgress::Staged { .. }), "expected snapshot frame to stage");

        let term_env = ReplicationEnvelope::terminal(
            &world_id,
            source,
            JOURNAL_VERSION,
            nonce,
            snap_cursor_after,
            frame_digest(&snap_wire),
        );
        let term_wire = SignedReplicationEnvelope::sign(term_env, &key)
            .ok_or_else(|| TestCaseError::fail("sign terminal returned None"))?
            .encode_frame()
            .map_err(|err| TestCaseError::fail(format!("encode terminal: {err}")))?;
        let progress = rx
            .accept_frame(&term_wire)
            .map_err(|err| TestCaseError::fail(format!("accept terminal frame: {err}")))?;
        let committed_cursor = match progress {
            ReceiverProgress::Committed { cursor, .. } => cursor,
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected Committed, got {other:?}"
                )));
            }
        };

        prop_assert_eq!(rx.committed_cursor(), Some(committed_cursor));
        prop_assert_eq!(rx.header_version(), Some(JOURNAL_VERSION));
        let on_disk = rx
            .read_journal()
            .map_err(|err| TestCaseError::fail(format!("read_journal: {err}")))?;
        prop_assert_eq!(&on_disk, &payload);

        // Reopen from the same directory: cursor and header version survive.
        let mut reopened = DurableReceiver::open(dir.path(), &world_id, source)
            .map_err(|err| TestCaseError::fail(format!("reopen: {err}")))?;
        prop_assert_eq!(reopened.committed_cursor(), Some(committed_cursor));
        prop_assert_eq!(reopened.header_version(), Some(JOURNAL_VERSION));
        prop_assert!(reopened.begin_incremental_session(next_nonce).is_ok());
        prop_assert!(reopened.session_active());
    }

    /// A frame signed by any key other than the receiver's pinned source is
    /// always refused and leaves the committed replica untouched.
    #[test]
    fn unpinned_signer_frame_is_always_refused(
        world_id in arb_world_id(),
        pinned_seed in any::<u8>(),
        attacker_delta in 1_u8..=255_u8,
        nonce in any::<[u8; SESSION_NONCE_BYTES]>(),
    ) {
        let attacker_seed = pinned_seed.wrapping_add(attacker_delta);
        let pinned_key = make_key(pinned_seed);
        let attacker_key = make_key(attacker_seed);
        let dir = TempDir::new()
            .map_err(|err| TestCaseError::fail(format!("TempDir::new: {err}")))?;

        let mut rx = DurableReceiver::open(dir.path(), &world_id, source_bytes(&pinned_key))
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;
        rx.begin_session(nonce);

        let payload = valid_journal_bytes(&world_id, JOURNAL_VERSION, &[]);
        // The forged envelope claims the attacker's own source and is
        // validly signed by the attacker key; the receiver's pinned source
        // is the pinned key, so the frame must still be refused. (The
        // current signer refuses to sign an envelope whose claimed source
        // is not the signing key, so an envelope claiming the pinned
        // source cannot even be produced with the attacker key.)
        let forged_env = ReplicationEnvelope::snapshot(
            &world_id,
            source_bytes(&attacker_key),
            JOURNAL_VERSION,
            nonce,
            [0_u8; 32],
            payload,
        )
        .map_err(|err| TestCaseError::fail(format!("build forged envelope: {err}")))?;
        let frame_bytes = SignedReplicationEnvelope::sign(forged_env, &attacker_key)
            .ok_or_else(|| TestCaseError::fail("sign forged returned None"))?
            .encode_frame()
            .map_err(|err| TestCaseError::fail(format!("encode forged: {err}")))?;

        prop_assert!(matches!(
            rx.accept_frame(&frame_bytes),
            Err(ReceiverError::Replication(_))
        ));
        prop_assert_eq!(rx.committed_cursor(), None);
    }

    /// Opening a directory whose `journal.jsonl` carries an unsupported header
    /// version (`0` or `> MAX_JOURNAL_VERSION`) or a mismatched `world_id`
    /// fails loudly with `ReceiverError::CorruptReplica`.
    #[test]
    fn corrupt_or_unsupported_version_journal_fails_open(
        world_id in arb_world_id(),
        other_world in arb_world_id(),
        key_seed in any::<u8>(),
        future_delta in 1_u32..=100_u32,
    ) {
        let source = source_bytes(&make_key(key_seed));

        // Future unsupported header version.
        let dir_future = TempDir::new()
            .map_err(|err| TestCaseError::fail(format!("TempDir future: {err}")))?;
        let bad_ver = MAX_JOURNAL_VERSION.saturating_add(future_delta);
        let future_bytes = valid_journal_bytes(&world_id, bad_ver, &[]);
        std::fs::write(dir_future.path().join(REPLICA_JOURNAL_FILE), &future_bytes)
            .map_err(|err| TestCaseError::fail(format!("write future journal: {err}")))?;
        prop_assert!(matches!(
            DurableReceiver::open(dir_future.path(), &world_id, source),
            Err(ReceiverError::CorruptReplica(_))
        ));

        // World ID mismatch on disk.
        if world_id != other_world {
            let dir_mismatch = TempDir::new()
                .map_err(|err| TestCaseError::fail(format!("TempDir mismatch: {err}")))?;
            let other_bytes = valid_journal_bytes(&other_world, JOURNAL_VERSION, &[]);
            std::fs::write(
                dir_mismatch.path().join(REPLICA_JOURNAL_FILE),
                &other_bytes,
            )
            .map_err(|err| TestCaseError::fail(format!("write mismatch journal: {err}")))?;
            prop_assert!(matches!(
                DurableReceiver::open(dir_mismatch.path(), &world_id, source),
                Err(ReceiverError::CorruptReplica(_))
            ));
        }
    }
}
