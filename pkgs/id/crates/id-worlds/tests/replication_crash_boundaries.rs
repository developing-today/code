//! Deterministic process-death and surviving-disk recovery boundaries (#19880).
//!
//! The oracle is a finite committed-boundary model: exact journal bytes and
//! recomputed cursors, plus a canonical restored-state hash, must equal the old
//! or new committed image as specified at each cut. Byte equality also rules out
//! duplicate event application. A local Sync writer supplies the crash images;
//! the shared harness supplies signed sessions and independent replica commits
//! for the source-storage-loss scenario.
//!
//! Child processes exit without unwinding: no graceful shutdown or journal Drop
//! can repair the cut. Public Sync append returns only after sync_data, so the
//! append-return and explicit-sync-return cuts cannot split that syscall. The
//! receiver's private append/rename windows are modeled with their exact disk
//! artifacts, not production hooks. These are process-death/surviving-filesystem
//! tests, not a power-loss/filesystem-ordering simulator.
//!
//! Permanent source-disk loss is a different guarantee: recovery stops at the
//! last replica terminal, NOT the writer's Sync acknowledgement. Replication
//! has no writer-side replica-commit acknowledgement and promises no zero RPO.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, dead_code)]

#[path = "common/replication_chaos.rs"]
mod common;

use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::process::Command;

use common::ChaosHarness;
use ed25519_dalek::SigningKey;
use id_worlds::directory::Directory;
use id_worlds::world::{
    DurableReceiver, JournalAckMode, JournalEntry, ReplicationEnvelope, SESSION_NONCE_BYTES,
    SignedReplicationEnvelope, WorldJournal, WorldLimits, chain_base_cursor, chain_payload,
    frame_digest, restore_replica_journal,
};
use id_worlds::world_limits::RuntimeLimits;
use id_worlds::world_session::WorldService;
use id_worlds::world_store::{FileJournal, open_replica, open_world};
use tempfile::TempDir;

const WORLD: &str = "replication-crash-boundaries";
const CHILD_CUT: &str = "ID_REPLICATION_CRASH_CUT";
const CHILD_DIR: &str = "ID_REPLICATION_CRASH_DIR";
const CRASH_EXIT: i32 = 73;

fn source_key() -> SigningKey {
    SigningKey::from_bytes(&[71; 32])
}

fn source() -> [u8; 32] {
    *source_key().verifying_key().as_bytes()
}

async fn images() -> (Vec<u8>, Vec<u8>, u32, id_worlds::world::JoinCapability) {
    let dir = TempDir::new().unwrap();
    let (service, _) = open_world(
        dir.path(),
        WORLD,
        WorldLimits::default(),
        RuntimeLimits::default(),
        |handle| WorldService::new(handle, None),
    )
    .await
    .unwrap();
    let (_, token) = service
        .world()
        .issue("crash participant", id_worlds::world::WorldScopes::GUEST)
        .await
        .unwrap();
    service
        .world()
        .chat(token.clone(), "baseline")
        .await
        .unwrap();
    let old = fs::read(dir.path().join("journal.jsonl")).unwrap();
    service
        .world()
        .chat(token.clone(), "exactly-once-after-restart")
        .await
        .unwrap();
    let new = fs::read(dir.path().join("journal.jsonl")).unwrap();
    service.world().shutdown().await.unwrap();
    assert!(new.starts_with(&old));
    assert!(new.len() > old.len());
    let version = header_version(&old);
    (old, new, version, token)
}

fn header_version(bytes: &[u8]) -> u32 {
    match serde_json::from_slice::<JournalEntry>(
        bytes.split_inclusive(|byte| *byte == b'\n').next().unwrap(),
    )
    .unwrap()
    {
        JournalEntry::Created { version, .. } => version,
        _ => panic!("fixture must begin with its Created header"),
    }
}

fn write_synced(path: &Path, bytes: &[u8]) {
    let mut file = File::create(path).unwrap();
    file.write_all(bytes).unwrap();
    file.sync_all().unwrap();
}

fn run_crash(dir: &Path, cut: &str) {
    let status = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "test_crash_child", "--nocapture"])
        .env(CHILD_CUT, cut)
        .env(CHILD_DIR, dir)
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(CRASH_EXIT), "cut {cut} was reached");
}

fn signed(envelope: ReplicationEnvelope) -> Vec<u8> {
    SignedReplicationEnvelope::sign(envelope, &source_key())
        .unwrap()
        .encode_frame()
        .unwrap()
}

/// Oracle: child must reach exactly the named operation, then terminate without
/// running destructors. Ordinary test discovery runs this helper as a no-op.
#[test]
fn test_crash_child() {
    let Ok(cut) = std::env::var(CHILD_CUT) else {
        return;
    };
    let dir = std::path::PathBuf::from(std::env::var_os(CHILD_DIR).unwrap());
    let old = fs::read(dir.join("old.jsonl")).unwrap();
    let new = fs::read(dir.join("new.jsonl")).unwrap();
    if cut.starts_with("writer-") {
        let (mut journal, _) = FileJournal::open(&dir.join("journal.jsonl"), WORLD).unwrap();
        assert_eq!(journal.ack_mode(), JournalAckMode::Sync);
        for line in new[old.len()..].split_inclusive(|byte| *byte == b'\n') {
            let entry: JournalEntry = serde_json::from_slice(line).unwrap();
            journal.append(&entry).unwrap();
        }
        match cut.as_str() {
            "writer-append-sync-return" => {}
            "writer-explicit-sync-return" => journal.sync().unwrap(),
            "writer-feed-captured" => {
                let _pinned_source = journal.replication_snapshot_source().unwrap();
                std::process::exit(CRASH_EXIT);
            }
            "writer-feed-read" => {
                assert_eq!(
                    journal
                        .replication_snapshot_source()
                        .unwrap()
                        .read()
                        .unwrap()
                        .bytes,
                    new
                );
            }
            _ => panic!("unknown writer cut {cut}"),
        }
    } else {
        let (journal, _) = FileJournal::open(&dir.join("journal.jsonl"), WORLD).unwrap();
        let version = journal.replication_header_version().unwrap();
        drop(journal);
        let mut receiver = DurableReceiver::open(&dir, WORLD, source()).unwrap();
        let nonce = [29; SESSION_NONCE_BYTES];
        receiver.begin_session(nonce);
        let payload = if cut.starts_with("replica-snapshot-") {
            &new
        } else {
            &old
        };
        let snapshot = ReplicationEnvelope::snapshot(
            WORLD,
            source(),
            version,
            nonce,
            [0; 32],
            payload.clone(),
        )
        .unwrap();
        let cursor = snapshot.cursor_after;
        let frame = signed(snapshot);
        receiver.accept_frame(&frame).unwrap();
        if cut.starts_with("replica-tail-") {
            let terminal = signed(ReplicationEnvelope::terminal(
                WORLD,
                source(),
                version,
                nonce,
                cursor,
                frame_digest(&frame),
            ));
            receiver.accept_frame(&terminal).unwrap();
            let tail = signed(
                ReplicationEnvelope::tail(
                    WORLD,
                    source(),
                    version,
                    nonce,
                    cursor,
                    frame_digest(&terminal),
                    new[old.len()..].to_vec(),
                )
                .unwrap(),
            );
            receiver.accept_frame(&tail).unwrap();
            if cut == "replica-tail-terminal" {
                let cursor = chain_payload(cursor, &new[old.len()..]).unwrap();
                receiver
                    .accept_frame(&signed(ReplicationEnvelope::terminal(
                        WORLD,
                        source(),
                        version,
                        nonce,
                        cursor,
                        frame_digest(&tail),
                    )))
                    .unwrap();
            } else {
                assert_eq!(cut, "replica-tail-staged");
            }
        } else if cut == "replica-snapshot-terminal" {
            receiver
                .accept_frame(&signed(ReplicationEnvelope::terminal(
                    WORLD,
                    source(),
                    version,
                    nonce,
                    cursor,
                    frame_digest(&frame),
                )))
                .unwrap();
        } else {
            assert_eq!(cut, "replica-snapshot-staged");
        }
        assert_eq!(
            receiver.read_journal().unwrap(),
            if cut.ends_with("terminal") { new } else { old }
        );
    }
    std::process::exit(CRASH_EXIT);
}

/// Canonical restored-state oracle independent of scratch paths and sessions.
/// Covers the actual open_replica service's snapshot (history/participants),
/// records, sequence and program replay report, plus restored presence/replay.
/// The shared-harness disk-loss case has its own full hash; its copied journal
/// uses no token here. Bytes/cursor are checked separately in every case.
async fn state_hash(dir: &Path, token: Option<&id_worlds::world::JoinCapability>) -> [u8; 32] {
    let bytes = fs::read(dir.join("journal.jsonl")).unwrap();
    let restored = restore_replica_journal(
        WORLD,
        WorldLimits::default(),
        &bytes,
        &Directory::default(),
        &BTreeSet::new(),
    )
    .unwrap();
    let (service, report, cursor) = open_replica(
        dir,
        WORLD,
        source(),
        WorldLimits::default(),
        RuntimeLimits::default(),
        |handle| WorldService::new(handle, None),
    )
    .await
    .unwrap();
    let (sequence, records) = service.world().records();
    let snapshot = match token {
        Some(token) => Some(service.world().snapshot(token.clone()).await.unwrap()),
        None => None,
    };
    let state = serde_json::json!({
        "snapshot": snapshot,
        "sequence": sequence,
        "records": records.as_ref(),
        "report_sequence": report.sequence,
        "cursor_sequence": cursor.sequence,
        "cursor_entries": cursor.entries,
        "presence": restored.presence,
        "replay": restored.replay,
        "program": format!("{:?}", restored.program),
        "module_hash": report.module_hash,
        "replayed_inputs": report.replayed_inputs,
        "program_error": report.program_error,
    });
    service.world().shutdown().await.unwrap();
    *blake3::hash(&serde_json::to_vec(&state).unwrap()).as_bytes()
}

async fn expected_hash(bytes: &[u8], token: Option<&id_worlds::world::JoinCapability>) -> [u8; 32] {
    let dir = TempDir::new().unwrap();
    write_synced(&dir.path().join("journal.jsonl"), bytes);
    state_hash(dir.path(), token).await
}

async fn assert_recovered(
    dir: &Path,
    expected: &[u8],
    version: u32,
    hash: [u8; 32],
    token: Option<&id_worlds::world::JoinCapability>,
) {
    let receiver = DurableReceiver::open(dir, WORLD, source()).unwrap();
    assert_eq!(receiver.read_journal().unwrap(), expected);
    assert_eq!(
        receiver.committed_cursor(),
        Some(chain_payload(chain_base_cursor(WORLD, &source(), version), expected).unwrap())
    );
    assert!(!receiver.session_active());
    assert_eq!(state_hash(dir, token).await, hash);
}

/// Oracle: all Sync-acknowledged bytes survive exactly once across each public
/// append/sync/feed cut, and both replica and writer restore yield the same
/// state as the complete pre-crash journal. No shutdown runs in the child.
#[tokio::test]
async fn test_writer_process_death_with_surviving_disk() {
    let (old, new, version, token) = images().await;
    let hash = expected_hash(&new, Some(&token)).await;
    let expected_snapshot = restore_replica_journal(
        WORLD,
        WorldLimits::default(),
        &new,
        &Directory::default(),
        &BTreeSet::new(),
    )
    .unwrap()
    .core
    .snapshot(&token)
    .unwrap();
    for cut in [
        "writer-append-sync-return",
        "writer-explicit-sync-return",
        "writer-feed-captured",
        "writer-feed-read",
    ] {
        let dir = TempDir::new().unwrap();
        write_synced(&dir.path().join("journal.jsonl"), &old);
        write_synced(&dir.path().join("old.jsonl"), &old);
        write_synced(&dir.path().join("new.jsonl"), &new);
        run_crash(dir.path(), cut);
        assert_recovered(dir.path(), &new, version, hash, Some(&token)).await;
        let (service, report) = open_world(
            dir.path(),
            WORLD,
            WorldLimits::default(),
            RuntimeLimits::default(),
            |handle| WorldService::new(handle, None),
        )
        .await
        .unwrap();
        assert_eq!(fs::read(dir.path().join("journal.jsonl")).unwrap(), new);
        let (sequence, records) = service.world().records();
        assert_eq!(sequence, expected_snapshot.current_sequence);
        assert_eq!(report.sequence, expected_snapshot.current_sequence);
        assert_eq!(
            service.world().snapshot(token.clone()).await.unwrap(),
            expected_snapshot
        );
        assert!(
            records.is_empty(),
            "chat-only fixture has no program records"
        );
        service.world().shutdown().await.unwrap();
        assert_recovered(dir.path(), &new, version, hash, Some(&token)).await;
    }
}

/// Oracle: snapshot/tail staging without a terminal never changes committed
/// bytes, cursor or restored state, even when the process exits without Drop.
/// Conversely, a completed terminal must preserve the full new committed image.
#[tokio::test]
async fn test_replica_process_death_at_staging_and_terminal() {
    let (old, new, version, token) = images().await;
    let old_hash = expected_hash(&old, Some(&token)).await;
    let new_hash = expected_hash(&new, Some(&token)).await;
    for cut in [
        "replica-snapshot-staged",
        "replica-tail-staged",
        "replica-snapshot-terminal",
        "replica-tail-terminal",
    ] {
        let dir = TempDir::new().unwrap();
        write_synced(&dir.path().join("journal.jsonl"), &old);
        write_synced(&dir.path().join("old.jsonl"), &old);
        write_synced(&dir.path().join("new.jsonl"), &new);
        run_crash(dir.path(), cut);
        let (expected, hash) = if cut.ends_with("terminal") {
            (&new, new_hash)
        } else {
            (&old, old_hash)
        };
        assert_recovered(dir.path(), expected, version, hash, Some(&token)).await;
    }
}

/// Oracle: pending append recovery truncates to the last committed length for
/// EVERY byte-prefix of a real tail, including complete JSONL entry boundaries.
/// A second open is idempotent, and a subsequent signed snapshot reconnect can
/// commit the full new image without a stale marker truncating it again.
#[tokio::test]
async fn test_append_pending_partial_and_complete_tail_rollback() {
    let (old, new, version, token) = images().await;
    let old_hash = expected_hash(&old, Some(&token)).await;
    let new_hash = expected_hash(&new, Some(&token)).await;
    let tail = &new[old.len()..];
    for prefix in 0..=tail.len() {
        let dir = TempDir::new().unwrap();
        write_synced(&dir.path().join("journal.jsonl"), &old);
        write_synced(
            &dir.path().join("journal.jsonl.append-pending"),
            old.len().to_string().as_bytes(),
        );
        let mut file = OpenOptions::new()
            .append(true)
            .open(dir.path().join("journal.jsonl"))
            .unwrap();
        file.write_all(&tail[..prefix]).unwrap();
        file.sync_all().unwrap();
        drop(file);
        assert_recovered(dir.path(), &old, version, old_hash, Some(&token)).await;
        assert!(!dir.path().join("journal.jsonl.append-pending").exists());
        assert_recovered(dir.path(), &old, version, old_hash, Some(&token)).await;
        commit_snapshot(dir.path(), &new, version);
        assert_recovered(dir.path(), &new, version, new_hash, Some(&token)).await;
    }
}

fn commit_snapshot(dir: &Path, bytes: &[u8], version: u32) {
    let mut receiver = DurableReceiver::open(dir, WORLD, source()).unwrap();
    let nonce = [41; SESSION_NONCE_BYTES];
    receiver.begin_session(nonce);
    let envelope =
        ReplicationEnvelope::snapshot(WORLD, source(), version, nonce, [0; 32], bytes.to_vec())
            .unwrap();
    let cursor = envelope.cursor_after;
    let frame = signed(envelope);
    receiver.accept_frame(&frame).unwrap();
    receiver
        .accept_frame(&signed(ReplicationEnvelope::terminal(
            WORLD,
            source(),
            version,
            nonce,
            cursor,
            frame_digest(&frame),
        )))
        .unwrap();
}

/// Oracle: every prefix in the unrenamed installing file leaves the OLD image;
/// after a complete scratch-file rename the NEW image survives. No mixed image
/// is allowed, and open removes scratch debris before interpreting the journal.
#[tokio::test]
async fn test_snapshot_replacement_disk_boundaries() {
    let (old, new, version, token) = images().await;
    let old_hash = expected_hash(&old, Some(&token)).await;
    let new_hash = expected_hash(&new, Some(&token)).await;
    for prefix in 0..=new.len() {
        let dir = TempDir::new().unwrap();
        write_synced(&dir.path().join("journal.jsonl"), &old);
        write_synced(&dir.path().join("journal.jsonl.installing"), &new[..prefix]);
        assert_recovered(dir.path(), &old, version, old_hash, Some(&token)).await;
        assert!(!dir.path().join("journal.jsonl.installing").exists());
    }
    let dir = TempDir::new().unwrap();
    write_synced(&dir.path().join("journal.jsonl"), &old);
    write_synced(&dir.path().join("journal.jsonl.installing"), &new);
    fs::rename(
        dir.path().join("journal.jsonl.installing"),
        dir.path().join("journal.jsonl"),
    )
    .unwrap();
    assert_recovered(dir.path(), &new, version, new_hash, Some(&token)).await;
    // The post-directory-sync cut must also preserve the entire new image.
    File::open(dir.path()).unwrap().sync_all().unwrap();
    assert_recovered(dir.path(), &new, version, new_hash, Some(&token)).await;
}

/// Oracle: with the source unavailable, the replica restores ONLY its last
/// terminal commit. A newer writer Sync ack and staged tail cannot extend that
/// boundary. A snapshot reconnect with a surviving source restores parity.
#[tokio::test]
async fn test_writer_storage_loss_is_bounded_by_replica_terminal() {
    let mut harness = ChaosHarness::new(WORLD).await.unwrap();
    let committed = harness.observations().last().unwrap().clone();
    let committed_hash = harness.restored_state_hash(0).await.unwrap();
    harness.withhold_terminal(0, true).unwrap();
    let ack = harness
        .append_chat("ack-is-not-replica-commit")
        .await
        .unwrap();
    let staged = harness.observations().last().unwrap().clone();
    assert!(ack > committed.source_ack_sequence);
    assert!(staged.replicas[0].staged_bytes > 0);
    harness.restart_receiver(0).unwrap();
    let restarted = harness.observations().last().unwrap();
    assert_eq!(
        restarted.replicas[0].committed_cursor,
        committed.replicas[0].committed_cursor
    );
    assert_eq!(
        restarted.replicas[0].committed_journal,
        committed.replicas[0].committed_journal
    );
    assert_eq!(
        harness.restored_state_hash(0).await.unwrap(),
        committed_hash
    );
    assert_eq!(restarted.replicas[0].staged_bytes, 0);
    // Model permanent source loss by copying ONLY the replica's committed disk
    // image to a fresh recovery directory; source bytes are not an input.
    let recovery = TempDir::new().unwrap();
    write_synced(
        &recovery.path().join("journal.jsonl"),
        &restarted.replicas[0].committed_journal,
    );
    let hash = expected_hash(&committed.replicas[0].committed_journal, None).await;
    assert_recovered(
        recovery.path(),
        &committed.replicas[0].committed_journal,
        header_version(&committed.source_journal),
        hash,
        None,
    )
    .await;
    assert_ne!(
        fs::read(recovery.path().join("journal.jsonl")).unwrap(),
        staged.source_journal
    );
    // Separately: surviving-source reconnect can recover the newer boundary.
    harness.withhold_terminal(0, false).unwrap();
    harness.resync_snapshot(0).await.unwrap();
    assert_eq!(
        harness.restored_state_hash(0).await.unwrap(),
        harness.restored_state_hash(1).await.unwrap()
    );
}
