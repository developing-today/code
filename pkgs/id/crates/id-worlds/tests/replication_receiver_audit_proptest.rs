//! Property-based audit tests for `id_worlds::world::DurableReceiver`
//! (`pkgs/id/crates/id-worlds/src/world/replication_receiver.rs`, Refs #20785).
//!
//! Covers snapshot-first session guards, `abort_session` staging rollback,
//! incremental tail session commits across restarts, and crash-debris /
//! interrupted-append recovery at `DurableReceiver::open`.

#![allow(missing_docs)]

use ed25519_dalek::SigningKey;
use id_worlds::world::{
    DurableReceiver, JOURNAL_VERSION, JournalEntry, REPLICA_JOURNAL_FILE, ReceiverError,
    ReceiverProgress, ReplicationEnvelope, ReplicationKind, SESSION_NONCE_BYTES,
    SignedReplicationEnvelope, chain_base_cursor, frame_digest, journal_entry_line,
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
    "[a-z][a-z0-9-]{2,14}"
}

fn arb_cap() -> impl Strategy<Value = String> {
    "[a-z]{3,10}"
}

fn make_snapshot_bytes(world_id: &str, caps: &[String]) -> Vec<u8> {
    let mut out = journal_entry_line(&JournalEntry::Created {
        world_id: world_id.to_owned(),
        version: JOURNAL_VERSION,
    });
    for cap in caps {
        out.extend_from_slice(&journal_entry_line(&JournalEntry::CapsGranted {
            granted: vec![cap.clone()],
        }));
    }
    out
}

fn make_tail_bytes(caps: &[String]) -> Vec<u8> {
    let mut out = Vec::new();
    for cap in caps {
        out.extend_from_slice(&journal_entry_line(&JournalEntry::CapsGranted {
            granted: vec![cap.clone()],
        }));
    }
    out
}

fn sign_and_encode(
    env: ReplicationEnvelope,
    key: &SigningKey,
) -> Result<Vec<u8>, TestCaseError> {
    SignedReplicationEnvelope::sign(env, key)
        .ok_or_else(|| TestCaseError::fail("sign envelope returned None"))?
        .encode_frame()
        .map_err(|err| TestCaseError::fail(format!("encode frame: {err}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    /// A fresh reset session (`begin_session`) must reject a leading `Terminal`
    /// or `Tail` frame with `SessionMustStartWithSnapshot`, keeping the session
    /// live and the committed replica untouched.
    #[test]
    fn new_session_rejects_non_snapshot_first_frame(
        world_id in arb_world_id(),
        key_seed in any::<u8>(),
        nonce in any::<[u8; SESSION_NONCE_BYTES]>(),
        cap in arb_cap(),
    ) {
        let dir = TempDir::new()
            .map_err(|err| TestCaseError::fail(format!("TempDir::new: {err}")))?;
        let key = make_key(key_seed);
        let source = source_bytes(&key);
        let mut rx = DurableReceiver::open(dir.path(), &world_id, source)
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;
        rx.begin_session(nonce);

        let base = chain_base_cursor(&world_id, &source, JOURNAL_VERSION);
        let term_env = ReplicationEnvelope::terminal(
            &world_id,
            source,
            JOURNAL_VERSION,
            nonce,
            base,
            [0_u8; 32],
        );
        let term_wire = sign_and_encode(term_env, &key)?;
        prop_assert!(matches!(
            rx.accept_frame(&term_wire),
            Err(ReceiverError::SessionMustStartWithSnapshot)
        ), "expected the asserted error variant");
        prop_assert!(rx.session_active());
        prop_assert_eq!(rx.committed_cursor(), None);

        // A tail that starts at the chain base must open with the Created
        // journal header (production validate_payload_journal_header,
        // world/replication.rs Tail arm: starts_at_base requires the
        // header entry first) — a caps-only payload is unsignable
        // (sign() -> None via InvalidJournalHeader) and never reaches the
        // receiver this test is exercising. The header+caps payload (the
        // snapshot-bytes shape) is a valid signable tail; the receiver
        // still refuses it as a non-snapshot first frame.
        let tail_payload = make_snapshot_bytes(&world_id, &[cap]);
        let tail_env = ReplicationEnvelope::tail(
            &world_id,
            source,
            JOURNAL_VERSION,
            nonce,
            base,
            [0_u8; 32],
            tail_payload,
        )
        .map_err(|err| TestCaseError::fail(format!("build tail envelope: {err}")))?;
        let tail_wire = sign_and_encode(tail_env, &key)?;
        prop_assert!(matches!(
            rx.accept_frame(&tail_wire),
            Err(ReceiverError::SessionMustStartWithSnapshot)
        ), "expected the asserted error variant");
        prop_assert!(rx.session_active());
        prop_assert_eq!(rx.committed_cursor(), None);
        let journal = rx
            .read_journal()
            .map_err(|err| TestCaseError::fail(format!("read_journal: {err}")))?;
        prop_assert!(journal.is_empty());
    }

    /// Staging a valid snapshot without its terminal frame and calling
    /// `abort_session` discards all staged bytes without touching disk.
    #[test]
    fn abort_session_discards_staged_snapshot_without_mutating_disk(
        world_id in arb_world_id(),
        key_seed in any::<u8>(),
        nonce in any::<[u8; SESSION_NONCE_BYTES]>(),
        caps in prop::collection::vec(arb_cap(), 0..=3),
    ) {
        let dir = TempDir::new()
            .map_err(|err| TestCaseError::fail(format!("TempDir::new: {err}")))?;
        let key = make_key(key_seed);
        let source = source_bytes(&key);
        let payload = make_snapshot_bytes(&world_id, &caps);

        let mut rx = DurableReceiver::open(dir.path(), &world_id, source)
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;
        rx.begin_session(nonce);

        let snap_env = ReplicationEnvelope::snapshot(
            &world_id,
            source,
            JOURNAL_VERSION,
            nonce,
            [0_u8; 32],
            payload,
        )
        .map_err(|err| TestCaseError::fail(format!("build snapshot: {err}")))?;
        let snap_wire = sign_and_encode(snap_env, &key)?;
        let staged = rx
            .accept_frame(&snap_wire)
            .map_err(|err| TestCaseError::fail(format!("accept snapshot: {err}")))?;
        prop_assert!(matches!(
            staged,
            ReceiverProgress::Staged {
                kind: ReplicationKind::Snapshot,
                ..
            }
        ), "expected the asserted error variant");

        rx.abort_session();
        prop_assert!(!rx.session_active());
        prop_assert_eq!(rx.committed_cursor(), None);
        prop_assert_eq!(rx.header_version(), None);
        let journal = rx
            .read_journal()
            .map_err(|err| TestCaseError::fail(format!("read_journal: {err}")))?;
        prop_assert!(journal.is_empty());
    }

    /// An incremental tail session started after a committed snapshot appends
    /// exact tail bytes, advances the verified cursor, and survives reopen.
    #[test]
    fn incremental_tail_session_appends_and_survives_reopen(
        world_id in arb_world_id(),
        key_seed in any::<u8>(),
        nonce1 in any::<[u8; SESSION_NONCE_BYTES]>(),
        nonce2 in any::<[u8; SESSION_NONCE_BYTES]>(),
        base_caps in prop::collection::vec(arb_cap(), 0..=2),
        tail_caps in prop::collection::vec(arb_cap(), 1..=3),
    ) {
        let dir = TempDir::new()
            .map_err(|err| TestCaseError::fail(format!("TempDir::new: {err}")))?;
        let key = make_key(key_seed);
        let source = source_bytes(&key);
        let snap_payload = make_snapshot_bytes(&world_id, &base_caps);
        let tail_payload = make_tail_bytes(&tail_caps);

        let mut rx = DurableReceiver::open(dir.path(), &world_id, source)
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;
        rx.begin_session(nonce1);

        let snap_env = ReplicationEnvelope::snapshot(
            &world_id,
            source,
            JOURNAL_VERSION,
            nonce1,
            [0_u8; 32],
            snap_payload.clone(),
        )
        .map_err(|err| TestCaseError::fail(format!("build snapshot: {err}")))?;
        let snap_cursor = snap_env.cursor_after;
        let snap_wire = sign_and_encode(snap_env, &key)?;
        rx.accept_frame(&snap_wire)
            .map_err(|err| TestCaseError::fail(format!("accept snapshot: {err}")))?;

        let term1_env = ReplicationEnvelope::terminal(
            &world_id,
            source,
            JOURNAL_VERSION,
            nonce1,
            snap_cursor,
            frame_digest(&snap_wire),
        );
        let term1_wire = sign_and_encode(term1_env, &key)?;
        let commit1 = rx
            .accept_frame(&term1_wire)
            .map_err(|err| TestCaseError::fail(format!("commit snapshot: {err}")))?;
        let cursor1 = match commit1 {
            ReceiverProgress::Committed { cursor } => cursor,
            other => return Err(TestCaseError::fail(format!("expected Committed, got {other:?}"))),
        };
        prop_assert_eq!(cursor1, snap_cursor);

        // Start incremental session and commit a tail batch.
        rx.begin_incremental_session(nonce2)
            .map_err(|err| TestCaseError::fail(format!("begin_incremental_session: {err}")))?;
        let tail_env = ReplicationEnvelope::tail(
            &world_id,
            source,
            JOURNAL_VERSION,
            nonce2,
            cursor1,
            [0_u8; 32],
            tail_payload.clone(),
        )
        .map_err(|err| TestCaseError::fail(format!("build tail: {err}")))?;
        let tail_cursor = tail_env.cursor_after;
        let tail_wire = sign_and_encode(tail_env, &key)?;
        let staged_tail = rx
            .accept_frame(&tail_wire)
            .map_err(|err| TestCaseError::fail(format!("accept tail: {err}")))?;
        prop_assert!(matches!(
            staged_tail,
            ReceiverProgress::Staged {
                kind: ReplicationKind::Tail,
                cursor_after,
            } if cursor_after == tail_cursor
        ), "expected the asserted error variant");

        let term2_env = ReplicationEnvelope::terminal(
            &world_id,
            source,
            JOURNAL_VERSION,
            nonce2,
            tail_cursor,
            frame_digest(&tail_wire),
        );
        let term2_wire = sign_and_encode(term2_env, &key)?;
        let commit2 = rx
            .accept_frame(&term2_wire)
            .map_err(|err| TestCaseError::fail(format!("commit tail: {err}")))?;
        prop_assert_eq!(commit2, ReceiverProgress::Committed { cursor: tail_cursor });

        let mut expected = snap_payload;
        expected.extend_from_slice(&tail_payload);
        let on_disk = rx
            .read_journal()
            .map_err(|err| TestCaseError::fail(format!("read_journal: {err}")))?;
        prop_assert_eq!(&on_disk, &expected);

        let reopened = DurableReceiver::open(dir.path(), &world_id, source)
            .map_err(|err| TestCaseError::fail(format!("reopen: {err}")))?;
        prop_assert_eq!(reopened.committed_cursor(), Some(tail_cursor));
        prop_assert_eq!(reopened.header_version(), Some(JOURNAL_VERSION));
        let reopened_bytes = reopened
            .read_journal()
            .map_err(|err| TestCaseError::fail(format!("reopened read_journal: {err}")))?;
        prop_assert_eq!(&reopened_bytes, &expected);
    }

    /// Leftover scratch files (`*.installing`) and an interrupted tail append
    /// (`journal.jsonl.append-pending`) are cleaned and rolled back on `open`.
    #[test]
    fn open_cleans_leftover_installing_debris_and_rolls_back_append_pending(
        world_id in arb_world_id(),
        key_seed in any::<u8>(),
        nonce in any::<[u8; SESSION_NONCE_BYTES]>(),
        caps in prop::collection::vec(arb_cap(), 0..=2),
        trailing_junk in prop::collection::vec(any::<u8>(), 1..=32),
    ) {
        let dir = TempDir::new()
            .map_err(|err| TestCaseError::fail(format!("TempDir::new: {err}")))?;
        let key = make_key(key_seed);
        let source = source_bytes(&key);
        let snap_payload = make_snapshot_bytes(&world_id, &caps);

        let mut rx = DurableReceiver::open(dir.path(), &world_id, source)
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;
        rx.begin_session(nonce);

        let snap_env = ReplicationEnvelope::snapshot(
            &world_id,
            source,
            JOURNAL_VERSION,
            nonce,
            [0_u8; 32],
            snap_payload.clone(),
        )
        .map_err(|err| TestCaseError::fail(format!("build snapshot: {err}")))?;
        let snap_cursor = snap_env.cursor_after;
        let snap_wire = sign_and_encode(snap_env, &key)?;
        rx.accept_frame(&snap_wire)
            .map_err(|err| TestCaseError::fail(format!("accept snapshot: {err}")))?;
        let term_env = ReplicationEnvelope::terminal(
            &world_id,
            source,
            JOURNAL_VERSION,
            nonce,
            snap_cursor,
            frame_digest(&snap_wire),
        );
        let term_wire = sign_and_encode(term_env, &key)?;
        rx.accept_frame(&term_wire)
            .map_err(|err| TestCaseError::fail(format!("commit snapshot: {err}")))?;

        // Simulate crash debris + torn tail append.
        let installing_journal = dir.path().join("journal.jsonl.installing");
        let installing_dir = dir.path().join("directory.jsonl.installing");
        let append_pending = dir.path().join("journal.jsonl.append-pending");
        std::fs::write(&installing_journal, b"partial-snapshot")
            .map_err(|err| TestCaseError::fail(format!("write installing journal: {err}")))?;
        std::fs::write(&installing_dir, b"partial-dir")
            .map_err(|err| TestCaseError::fail(format!("write installing dir: {err}")))?;

        let mut torn_journal = snap_payload.clone();
        torn_journal.extend_from_slice(&trailing_junk);
        std::fs::write(dir.path().join(REPLICA_JOURNAL_FILE), &torn_journal)
            .map_err(|err| TestCaseError::fail(format!("write torn journal: {err}")))?;
        std::fs::write(&append_pending, snap_payload.len().to_string())
            .map_err(|err| TestCaseError::fail(format!("write append-pending: {err}")))?;

        let recovered = DurableReceiver::open(dir.path(), &world_id, source)
            .map_err(|err| TestCaseError::fail(format!("reopen after crash: {err}")))?;
        prop_assert!(!installing_journal.exists());
        prop_assert!(!installing_dir.exists());
        prop_assert!(!append_pending.exists());
        prop_assert_eq!(recovered.committed_cursor(), Some(snap_cursor));
        let restored = recovered
            .read_journal()
            .map_err(|err| TestCaseError::fail(format!("read restored journal: {err}")))?;
        prop_assert_eq!(&restored, &snap_payload);
    }
}
