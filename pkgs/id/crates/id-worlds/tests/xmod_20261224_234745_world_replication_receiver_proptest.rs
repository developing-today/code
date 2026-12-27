//! Property-based tests for `world::replication_receiver` (`Refs #20785`).
//!
//! Producer: Gemini (generic runtime name) | Run: 2026-12-24T23:47:45-06:00 / 2026-12-25T05:47:45Z
//! Seed: Gemini|2026-12-24T23:47:45-06:00|2026-12-25T05:47:45Z

use std::fs;

use ed25519_dalek::SigningKey;
use id_worlds::world::{
    DurableReceiver, JOURNAL_VERSION, JournalEntry, REPLICATION_ENVELOPE_VERSION,
    REPLICA_JOURNAL_FILE, ReceiverError, ReceiverProgress, ReplicationCursor, ReplicationEnvelope,
    ReplicationKind, SESSION_NONCE_BYTES, SignedReplicationEnvelope, chain_base_cursor,
    chain_payload, frame_digest, journal_entry_line, payload_digest,
};
use proptest::prelude::*;
use tempfile::TempDir;

fn make_journal(world_id: &str, caps: &[String]) -> Vec<u8> {
    let mut bytes = journal_entry_line(&JournalEntry::Created {
        world_id: world_id.to_owned(),
        version: JOURNAL_VERSION,
    });
    if !caps.is_empty() {
        bytes.extend_from_slice(&journal_entry_line(&JournalEntry::CapsGranted {
            granted: caps.to_vec(),
        }));
    }
    bytes
}

fn sign_frame(envelope: ReplicationEnvelope, key: &SigningKey) -> Result<Vec<u8>, String> {
    // Current API: `sign` returns `Option` — `None` is signing declined
    // (signer is not the envelope's claimed source, or the envelope fails
    // an envelope-local validation rule). Surface that as this helper's Err.
    let signed = SignedReplicationEnvelope::sign(envelope, key)
        .ok_or_else(|| "sign failed: signing declined".to_string())?;
    signed
        .encode_frame()
        .map_err(|err| format!("encode_frame failed: {err}"))
}

/// Current API: `chain_payload` returns
/// `Result<ReplicationCursor, ReplicationError>`; unwrap it centrally here
/// (as a `String` error, matching `sign_frame`) instead of at every site.
fn chained(cursor: ReplicationCursor, payload: &[u8]) -> Result<ReplicationCursor, String> {
    chain_payload(cursor, payload).map_err(|err| format!("chain_payload failed: {err}"))
}

proptest! {
    #[test]
    fn receiver_no_session_and_incremental_without_base_fail_closed(
        world_id in "[a-z][a-z0-9_-]{2,14}",
        key_seed in 1u8..250,
        nonce_byte in any::<u8>(),
        raw_frame in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let dir = match TempDir::new() {
            Ok(d) => d,
            Err(err) => return Err(TestCaseError::fail(format!("tempdir failed: {err}"))),
        };
        let key = SigningKey::from_bytes(&[key_seed; 32]);
        let source = *key.verifying_key().as_bytes();
        let mut rx = match DurableReceiver::open(dir.path(), &world_id, source) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("open failed: {err}"))),
        };

        prop_assert_eq!(rx.committed_cursor(), None);
        prop_assert_eq!(rx.header_version(), None);
        prop_assert!(!rx.session_active());
        prop_assert!(matches!(rx.accept_frame(&raw_frame), Err(ReceiverError::NoSession)));
        prop_assert!(matches!(
            rx.begin_incremental_session([nonce_byte; SESSION_NONCE_BYTES]),
            Err(ReceiverError::NoCommittedBase)
        ));
    }

    #[test]
    fn receiver_snapshot_tail_commit_and_restart_recovery(
        world_id in "[a-z][a-z0-9_-]{2,14}",
        key_seed in 1u8..250,
        nonce_byte in any::<u8>(),
        cap_name in "[a-z]{3,10}",
        tail_cap in "[a-z]{3,10}",
    ) {
        let dir = match TempDir::new() {
            Ok(d) => d,
            Err(err) => return Err(TestCaseError::fail(format!("tempdir failed: {err}"))),
        };
        let key = SigningKey::from_bytes(&[key_seed; 32]);
        let wrong_key = SigningKey::from_bytes(&[key_seed.wrapping_add(1); 32]);
        let source = *key.verifying_key().as_bytes();
        let nonce = [nonce_byte; SESSION_NONCE_BYTES];

        let mut rx = match DurableReceiver::open(dir.path(), &world_id, source) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("open failed: {err}"))),
        };
        rx.begin_session(nonce);
        prop_assert!(rx.session_active());

        let base = chain_base_cursor(&world_id, &source, JOURNAL_VERSION);
        let snap_bytes = make_journal(&world_id, std::slice::from_ref(&cap_name));
        let snap_cursor = match chained(base, &snap_bytes) {
            Ok(c) => c,
            Err(err) => return Err(TestCaseError::fail(err)),
        };

        // Unpinned signer frame must be rejected without mutating committed state.
        // Current `sign` declines to sign an envelope whose claimed source is
        // not the signer, so — mirroring production's own receiver test for an
        // untrusted source — the stranger is the envelope's claimed source and
        // its cursors chain from the stranger's base; the receiver (pinned to
        // `source`) rejects it as an untrusted source.
        let wrong_source = *wrong_key.verifying_key().as_bytes();
        let wrong_base = chain_base_cursor(&world_id, &wrong_source, JOURNAL_VERSION);
        let wrong_cursor = match chained(wrong_base, &snap_bytes) {
            Ok(c) => c,
            Err(err) => return Err(TestCaseError::fail(err)),
        };
        let wrong_env = ReplicationEnvelope {
            version: REPLICATION_ENVELOPE_VERSION,
            world_id: world_id.clone(),
            source: wrong_source,
            header_version: JOURNAL_VERSION,
            kind: ReplicationKind::Snapshot,
            session_nonce: nonce,
            cursor_before: wrong_base,
            cursor_after: wrong_cursor,
            prev_frame_digest: [0; 32],
            payload_digest: payload_digest(&snap_bytes),
            payload: snap_bytes.clone(),
        };
        let wrong_frame = match sign_frame(wrong_env, &wrong_key) {
            Ok(f) => f,
            Err(err) => return Err(TestCaseError::fail(err)),
        };
        prop_assert!(matches!(
            rx.accept_frame(&wrong_frame),
            Err(ReceiverError::Replication(_))
        ));
        prop_assert_eq!(rx.committed_cursor(), None);

        // Signed snapshot + terminal commits durably.
        let snap_env = ReplicationEnvelope {
            version: REPLICATION_ENVELOPE_VERSION,
            world_id: world_id.clone(),
            source,
            header_version: JOURNAL_VERSION,
            kind: ReplicationKind::Snapshot,
            session_nonce: nonce,
            cursor_before: base,
            cursor_after: snap_cursor,
            prev_frame_digest: [0; 32],
            payload_digest: payload_digest(&snap_bytes),
            payload: snap_bytes.clone(),
        };
        let snap_frame = match sign_frame(snap_env, &key) {
            Ok(f) => f,
            Err(err) => return Err(TestCaseError::fail(err)),
        };
        let snap_digest = frame_digest(&snap_frame);
        let staged = match rx.accept_frame(&snap_frame) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("snapshot accept failed: {err}"))),
        };
        prop_assert_eq!(
            staged,
            ReceiverProgress::Staged {
                kind: ReplicationKind::Snapshot,
                cursor_after: snap_cursor,
            }
        );
        // Still uncommitted until terminal frame arrives.
        prop_assert_eq!(rx.committed_cursor(), None);

        let term_env = ReplicationEnvelope {
            version: REPLICATION_ENVELOPE_VERSION,
            world_id: world_id.clone(),
            source,
            header_version: JOURNAL_VERSION,
            kind: ReplicationKind::Terminal,
            session_nonce: nonce,
            cursor_before: snap_cursor,
            cursor_after: snap_cursor,
            prev_frame_digest: snap_digest,
            payload_digest: payload_digest(&[]),
            payload: Vec::new(),
        };
        let term_frame = match sign_frame(term_env, &key) {
            Ok(f) => f,
            Err(err) => return Err(TestCaseError::fail(err)),
        };
        let term_digest = frame_digest(&term_frame);
        let committed = match rx.accept_frame(&term_frame) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("terminal accept failed: {err}"))),
        };
        prop_assert_eq!(
            committed,
            ReceiverProgress::Committed {
                cursor: snap_cursor,
            }
        );
        prop_assert_eq!(rx.committed_cursor(), Some(snap_cursor));

        // Append a signed tail batch + terminal frame.
        let tail_bytes = journal_entry_line(&JournalEntry::CapsGranted {
            granted: vec![tail_cap],
        });
        let tail_cursor = match chained(snap_cursor, &tail_bytes) {
            Ok(c) => c,
            Err(err) => return Err(TestCaseError::fail(err)),
        };
        let tail_env = ReplicationEnvelope {
            version: REPLICATION_ENVELOPE_VERSION,
            world_id: world_id.clone(),
            source,
            header_version: JOURNAL_VERSION,
            kind: ReplicationKind::Tail,
            session_nonce: nonce,
            cursor_before: snap_cursor,
            cursor_after: tail_cursor,
            prev_frame_digest: term_digest,
            payload_digest: payload_digest(&tail_bytes),
            payload: tail_bytes.clone(),
        };
        let tail_frame = match sign_frame(tail_env, &key) {
            Ok(f) => f,
            Err(err) => return Err(TestCaseError::fail(err)),
        };
        let tail_digest = frame_digest(&tail_frame);
        prop_assert_eq!(
            rx.accept_frame(&tail_frame).ok(),
            Some(ReceiverProgress::Staged {
                kind: ReplicationKind::Tail,
                cursor_after: tail_cursor,
            })
        );

        let tail_term_env = ReplicationEnvelope {
            version: REPLICATION_ENVELOPE_VERSION,
            world_id: world_id.clone(),
            source,
            header_version: JOURNAL_VERSION,
            kind: ReplicationKind::Terminal,
            session_nonce: nonce,
            cursor_before: tail_cursor,
            cursor_after: tail_cursor,
            prev_frame_digest: tail_digest,
            payload_digest: payload_digest(&[]),
            payload: Vec::new(),
        };
        let tail_term_frame = match sign_frame(tail_term_env, &key) {
            Ok(f) => f,
            Err(err) => return Err(TestCaseError::fail(err)),
        };
        prop_assert_eq!(
            rx.accept_frame(&tail_term_frame).ok(),
            Some(ReceiverProgress::Committed {
                cursor: tail_cursor,
            })
        );

        // Aborting session leaves committed journal intact; reopen recovers exact cursor.
        rx.abort_session();
        prop_assert!(!rx.session_active());
        let reopened = match DurableReceiver::open(dir.path(), &world_id, source) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("reopen failed: {err}"))),
        };
        prop_assert_eq!(reopened.committed_cursor(), Some(tail_cursor));
        prop_assert_eq!(reopened.header_version(), Some(JOURNAL_VERSION));
        let mut expected_bytes = snap_bytes;
        expected_bytes.extend_from_slice(&tail_bytes);
        let on_disk = match reopened.read_journal() {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("read_journal failed: {err}"))),
        };
        prop_assert_eq!(on_disk, expected_bytes);
    }

    #[test]
    fn receiver_corrupt_journal_on_disk_rejected_at_open(
        world_id in "[a-z][a-z0-9_-]{2,14}",
        key_seed in 1u8..250,
        garbage in "[^{}\\n]{1,64}",
    ) {
        let dir = match TempDir::new() {
            Ok(d) => d,
            Err(err) => return Err(TestCaseError::fail(format!("tempdir failed: {err}"))),
        };
        let key = SigningKey::from_bytes(&[key_seed; 32]);
        let source = *key.verifying_key().as_bytes();
        let journal_path = dir.path().join(REPLICA_JOURNAL_FILE);
        if let Err(err) = fs::write(&journal_path, garbage.as_bytes()) {
            return Err(TestCaseError::fail(format!("write failed: {err}")));
        }
        prop_assert!(matches!(
            DurableReceiver::open(dir.path(), &world_id, source),
            Err(ReceiverError::CorruptReplica(_))
        ));
    }
}
