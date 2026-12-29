#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Comprehensive integration and property-test suite for R12-M2 (#20628):
//! Hosted Worlds v3 R2 — `ReplicaCursor` Staleness Contract & Hosted Placement.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use ed25519_dalek::SigningKey;
use id_worlds::directory::{Actor, Directory, DirectoryEntry};
use id_worlds::directory_auth::Caller;
use id_worlds::directory_view::DirectoryAction;
use id_worlds::host::{HostFile, HostLifecycle, Supervisor, import_into_root, open_in_root};
use id_worlds::host_drill::{WorldTombstone, append_world_tombstone};
use id_worlds::host_migration::{
    self, InboundMigrationMarker, MIGRATION_RECEIPT_VERSION, MigrationError, prepare_offline,
    write_inbound_marker,
};
use id_worlds::host_replica::{
    HostReplicaRegistry, REPLICA_DIR_NAME, REPLICA_REGISTRY_FILE, ReplicaError, read_writer_head,
};
use id_worlds::world::{
    Authority, CapabilityBounds, FileScope, Isolation, JoinCapability, JournalEntry,
    MAX_JOURNAL_VERSION, PromotionPolicy, ReplicaCursor, ReplicaLagState, ReplicaStatus,
    ReplicationEnvelope, SignedAdmissionLease, SignedReplicationEnvelope, WorldEvent,
    WorldEventKind, WorldHandle, WorldLimits, WorldPolicy, WorldProgram, WorldScopes, WriterHead,
    frame_digest, inspect_replica_cursor, journal_entry_line, parse_replica_journal,
    restore_replica_journal, serve_replica,
};
use id_worlds::world_export::{export_world_to_file, journal_digest_bytes};
use id_worlds::world_limits::{RuntimeLimits, WorldExecutionProfile};
use id_worlds::world_session::WorldService;
use id_worlds::world_store::{open_replica_with_admission, open_world};
use proptest::prelude::*;
use tempfile::TempDir;

struct CounterProgram {
    count: u64,
}

impl WorldProgram for CounterProgram {
    fn update(&mut self, _event: &WorldEvent) -> anyhow::Result<()> {
        self.count += 1;
        Ok(())
    }

    fn records(&mut self) -> anyhow::Result<Option<String>> {
        Ok(Some(serde_json::json!({ "count": self.count }).to_string()))
    }
}

fn now_unix_ms() -> u64 {
    u64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap()
}

fn signing_key(byte: u8) -> SigningKey {
    SigningKey::from_bytes(&[byte; 32])
}

async fn export_seeded_world(
    writer_root: &Path,
    world_id: &str,
    key: &SigningKey,
    chats: &[&str],
    export_path: &Path,
) -> (id_worlds::world_export::ExportManifest, JoinCapability) {
    let dir = writer_root.join(world_id);
    let (service, _) = open_world(
        &dir,
        world_id,
        WorldLimits::default(),
        RuntimeLimits::default(),
        |handle| WorldService::new(handle, None),
    )
    .await
    .unwrap();
    let (_, token) = service
        .world()
        .issue("ann", WorldScopes::GUEST)
        .await
        .unwrap();
    for msg in chats {
        service
            .world()
            .chat(token.clone(), (*msg).to_owned())
            .await
            .unwrap();
    }
    let manifest = export_world_to_file(&service, key, export_path)
        .await
        .unwrap();
    service.world().shutdown().await.unwrap();
    (manifest, token)
}

fn build_signed_snapshot_frames_with_directory(
    world_id: &str,
    key: &SigningKey,
    session_nonce: [u8; 16],
    journal_bytes: &[u8],
    directory_bytes: Option<&[u8]>,
) -> Vec<Vec<u8>> {
    let entries = parse_replica_journal(journal_bytes, world_id).unwrap();
    let header_version = match entries.first() {
        Some(JournalEntry::Created { version, .. }) => *version,
        _ => panic!("missing Created header"),
    };
    let source = key.verifying_key().to_bytes();
    let snap_env = ReplicationEnvelope::snapshot(
        world_id,
        source,
        header_version,
        session_nonce,
        [0u8; 32],
        journal_bytes.to_vec(),
    )
    .unwrap();
    let cursor_after = snap_env.cursor_after;
    let snap_signed = SignedReplicationEnvelope::sign(snap_env, key).unwrap();
    let snap_wire = snap_signed.encode_frame().unwrap();
    let mut prev = frame_digest(&snap_wire);
    let mut frames = vec![snap_wire];

    if let Some(dir_payload) = directory_bytes {
        let dir_env = ReplicationEnvelope::directory(
            world_id,
            source,
            header_version,
            session_nonce,
            cursor_after,
            prev,
            dir_payload.to_vec(),
        );
        let dir_signed = SignedReplicationEnvelope::sign(dir_env, key).unwrap();
        let dir_wire = dir_signed.encode_frame().unwrap();
        prev = frame_digest(&dir_wire);
        frames.push(dir_wire);
    }

    let term_env = ReplicationEnvelope::terminal(
        world_id,
        source,
        header_version,
        session_nonce,
        cursor_after,
        prev,
    );
    let term_signed = SignedReplicationEnvelope::sign(term_env, key).unwrap();
    let term_wire = term_signed.encode_frame().unwrap();
    frames.push(term_wire);
    frames
}

fn build_signed_snapshot_frames(
    world_id: &str,
    key: &SigningKey,
    session_nonce: [u8; 16],
    journal_bytes: &[u8],
) -> Vec<Vec<u8>> {
    build_signed_snapshot_frames_with_directory(world_id, key, session_nonce, journal_bytes, None)
}

fn dir_entry_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

// =============================================================================
// Group 1 — Exact ReplicaCursor & Serialization (proptest! + boundaries)
// =============================================================================

#[derive(Clone, Debug)]
enum Op {
    Chat,
    Input,
    Issue,
}

fn op_strategy() -> impl Strategy<Value = Op> {
    prop_oneof![Just(Op::Chat), Just(Op::Input), Just(Op::Issue)]
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: std::env::var("PROPTEST_CASES")
            .ok()
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(32),
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn proptest_arbitrary_journal_prefix_lengths_exact_replica_cursor(
        ops in prop::collection::vec(op_strategy(), 0..=10),
        slice_seed in any::<usize>(),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            let tmp = TempDir::new().unwrap();
            let world_id = "prop-prefix-world";
            let wdir = tmp.path().join(world_id);
            let (svc, _) = open_world(
                &wdir,
                world_id,
                WorldLimits::default(),
                RuntimeLimits::default(),
                |handle| WorldService::new(handle, None),
            )
            .await
            .unwrap();
            let writer = svc.world();
            let (_, ann_token) = writer.issue("ann", WorldScopes::GUEST).await.unwrap();
            for (idx, op) in ops.iter().enumerate() {
                match op {
                    Op::Chat => {
                        writer
                            .chat(ann_token.clone(), format!("chat-{idx}"))
                            .await
                            .unwrap();
                    }
                    Op::Input => {
                        writer
                            .input(ann_token.clone(), format!("in-{idx}").into_bytes())
                            .await
                            .unwrap();
                    }
                    Op::Issue => {
                        let _ = writer
                            .issue(&format!("u-{idx}"), WorldScopes::JOIN)
                            .await
                            .unwrap();
                    }
                }
            }
            writer.shutdown().await.unwrap();
            let journal_path = wdir.join("journal.jsonl");

            let raw = std::fs::read(&journal_path).unwrap();
            let lines: Vec<&[u8]> = raw.split_inclusive(|&b| b == b'\n').collect();
            let total_entries = lines.len();
            assert!(total_entries >= 2);

            // Pick a valid prefix length k in 1..=total_entries (always including header-only k=1
            // and full journal k=total_entries across cases).
            let k = (slice_seed % total_entries) + 1;
            let prefix_len: usize = lines.iter().take(k).map(|l| l.len()).sum();
            let prefix = &raw[..prefix_len];

            let expected_seq: u64 = lines
                .iter()
                .take(k)
                .filter_map(|line| serde_json::from_slice::<JournalEntry>(line).ok())
                .filter_map(|entry| match entry {
                    JournalEntry::Committed { event } => Some(event.sequence),
                    _ => None,
                })
                .next_back()
                .unwrap_or(0);

            let inspected = inspect_replica_cursor(world_id, prefix).unwrap();
            assert_eq!(inspected.entries, k as u64);
            assert_eq!(inspected.sequence, expected_seq);

            let restored = restore_replica_journal(
                world_id,
                WorldLimits::default(),
                prefix,
                &Directory::new(),
                &BTreeSet::new(),
            )
            .unwrap();
            assert_eq!(restored.cursor, inspected);
            let (replica, cursor) =
                serve_replica(restored, Box::new(CounterProgram { count: 0 })).unwrap();
            assert!(replica.is_read_only());
            assert_eq!(cursor, inspected);
            assert_eq!(replica.replica_cursor(), Some(inspected));

            let status = replica.replica_status().unwrap();
            assert_eq!(status.world_id, world_id);
            assert_eq!(status.cursor, inspected);
            assert!(status.is_replica);
            assert_eq!(status.promotion_policy, PromotionPolicy::NeverPromote);
            let status_json = serde_json::to_value(status).unwrap();
            assert_eq!(status_json["is_replica"], true);
            assert_eq!(status_json["promotion_policy"], "never_promote");
            assert_eq!(status_json["entries"], k as u64);
            assert_eq!(status_json["sequence"], expected_seq);

            // Only snapshot with `ann_token` when the prefix actually includes an Issued entry.
            let has_issued = lines
                .iter()
                .take(k)
                .filter_map(|line| serde_json::from_slice::<JournalEntry>(line).ok())
                .any(|entry| matches!(entry, JournalEntry::Issued { .. }));
            if has_issued {
                let snap = replica.snapshot(ann_token).await.unwrap();
                assert_eq!(snap.current_sequence, expected_seq);
                assert!(snap.events.iter().all(|e| e.sequence <= expected_seq));
            }
            replica.shutdown().await.unwrap();
        });
    }
}

#[test]
fn empty_header_only_and_promotion_policy_boundaries() {
    // 0-byte journal rejected.
    assert!(parse_replica_journal(b"", "w").is_err());
    assert!(inspect_replica_cursor("w", b"").is_err());

    // Header-only journal (entries=1, sequence=0) is valid.
    let header_line = journal_entry_line(&JournalEntry::Created {
        world_id: "header-only".to_owned(),
        version: MAX_JOURNAL_VERSION,
    });
    let cursor = inspect_replica_cursor("header-only", &header_line).unwrap();
    assert_eq!(
        cursor,
        ReplicaCursor {
            entries: 1,
            sequence: 0,
            header_version: MAX_JOURNAL_VERSION,
        }
    );
    let status = ReplicaStatus::new("header-only", cursor);
    status.validate().unwrap();
    let lag = status.compute_lag(&WriterHead::from_cursor(cursor));
    assert_eq!(lag.state, ReplicaLagState::CaughtUp);
    assert_eq!(lag.lag_entries, 0);
    assert_eq!(lag.ahead_entries, 0);
    assert_eq!(lag.behind_sequence, Some(0));

    // PromotionPolicy deserialization rejects everything except "never_promote".
    assert_eq!(
        serde_json::from_str::<PromotionPolicy>(r#""never_promote""#).unwrap(),
        PromotionPolicy::NeverPromote
    );
    for invalid in [
        r#""allow""#,
        r#""promote""#,
        r#""manual""#,
        r#""auto""#,
        r#""""#,
    ] {
        assert!(
            serde_json::from_str::<PromotionPolicy>(invalid).is_err(),
            "must reject {invalid}"
        );
    }

    // Tampered is_replica: false rejected by validate().
    let mut raw_json = serde_json::to_value(&status).unwrap();
    raw_json["is_replica"] = serde_json::json!(false);
    let tampered: ReplicaStatus = serde_json::from_value(raw_json).unwrap();
    assert!(tampered.validate().is_err());
}

// =============================================================================
// Group 2 — Lag & Staleness Exhaustive Matrix
// =============================================================================

#[test]
fn lag_and_staleness_exhaustive_matrix() {
    let digest_a = "11".repeat(32);
    let digest_b = "22".repeat(32);
    let cursor = ReplicaCursor {
        entries: 5,
        sequence: 2,
        header_version: MAX_JOURNAL_VERSION,
    };
    let status = ReplicaStatus::new("lag-world", cursor).with_journal_digest(&digest_a);

    // 1. Caught up (exact match + matching digest).
    let caught_up =
        status.compute_lag(&WriterHead::from_cursor(cursor).with_journal_digest(&digest_a));
    assert_eq!(caught_up.state, ReplicaLagState::CaughtUp);
    assert_eq!(caught_up.lag_entries, 0);
    assert_eq!(caught_up.ahead_entries, 0);
    assert_eq!(caught_up.behind_sequence, Some(0));

    // 2. Behind on both entries and sequence.
    let behind_both = status.compute_lag(&WriterHead::new(9, Some(4)));
    assert_eq!(behind_both.state, ReplicaLagState::Behind);
    assert_eq!(behind_both.lag_entries, 4);
    assert_eq!(behind_both.ahead_entries, 0);
    assert_eq!(behind_both.behind_sequence, Some(2));

    // 3. Behind on non-event entries (e.g., Issued capability) with same sequence.
    let behind_entries_only = status.compute_lag(&WriterHead::new(7, Some(2)));
    assert_eq!(behind_entries_only.state, ReplicaLagState::Behind);
    assert_eq!(behind_entries_only.lag_entries, 2);
    assert_eq!(behind_entries_only.behind_sequence, Some(0));

    // 4. Writer sequence unknown (None): entries alone classify CaughtUp / Behind / Ahead.
    let behind_no_seq = status.compute_lag(&WriterHead::new(8, None));
    assert_eq!(behind_no_seq.state, ReplicaLagState::Behind);
    assert_eq!(behind_no_seq.lag_entries, 3);
    assert_eq!(behind_no_seq.behind_sequence, None);

    // 5. Replica ahead of stale writer snapshot (zero underflow!).
    let ahead = status.compute_lag(&WriterHead::new(3, Some(1)));
    assert_eq!(ahead.state, ReplicaLagState::AheadOrDiverged);
    assert_eq!(ahead.lag_entries, 0);
    assert_eq!(ahead.ahead_entries, 2);
    assert_eq!(ahead.behind_sequence, None);

    // 6. Empty writer snapshot (entries=0, sequence=0 or None): zero underflow!
    let empty_writer = status.compute_lag(&WriterHead::new(0, Some(0)));
    assert_eq!(empty_writer.state, ReplicaLagState::AheadOrDiverged);
    assert_eq!(empty_writer.lag_entries, 0);
    assert_eq!(empty_writer.ahead_entries, 5);
    assert_eq!(empty_writer.behind_sequence, None);

    let empty_writer_no_seq = status.compute_lag(&WriterHead::new(0, None));
    assert_eq!(empty_writer_no_seq.state, ReplicaLagState::AheadOrDiverged);
    assert_eq!(empty_writer_no_seq.ahead_entries, 5);

    // 7. Equal cursor but different journal_digest -> AheadOrDiverged.
    let digest_div =
        status.compute_lag(&WriterHead::from_cursor(cursor).with_journal_digest(&digest_b));
    assert_eq!(digest_div.state, ReplicaLagState::AheadOrDiverged);
    assert_eq!(digest_div.lag_entries, 0);
    assert_eq!(digest_div.ahead_entries, 0);

    // 8. SequenceDiverged: same entries, different sequence.
    let eq_entries_diff_seq = status.compute_lag(&WriterHead::new(5, Some(3)));
    assert_eq!(eq_entries_diff_seq.state, ReplicaLagState::SequenceDiverged);

    // 9. SequenceDiverged: fewer entries in replica, higher sequence in replica.
    let crossed_a = status.compute_lag(&WriterHead::new(8, Some(1)));
    assert_eq!(crossed_a.state, ReplicaLagState::SequenceDiverged);
    assert_eq!(crossed_a.behind_sequence, None);

    // 10. SequenceDiverged: more entries in replica, lower sequence in replica (compacted writer).
    let crossed_b = status.compute_lag(&WriterHead::new(2, Some(9)));
    assert_eq!(crossed_b.state, ReplicaLagState::SequenceDiverged);
    assert_eq!(crossed_b.behind_sequence, Some(7));
}

// =============================================================================
// Group 3 — Hard Read-Only Mutation Refusal & Byte-Identical On-Disk Files
// =============================================================================

#[tokio::test]
async fn hosted_opened_replica_refuses_all_mutators_and_preserves_byte_identical_files() {
    let writer_root = TempDir::new().unwrap();
    let replica_root = TempDir::new().unwrap();
    let exports = TempDir::new().unwrap();
    let key = signing_key(0x11);
    let pinned = key.verifying_key().to_bytes();

    // Seed writer with directory sidecar + chat event.
    let wdir = writer_root.path().join("ro_world");
    let (service, _) = open_world(
        &wdir,
        "ro_world",
        WorldLimits::default(),
        RuntimeLimits::default(),
        |handle| WorldService::new(handle, None),
    )
    .await
    .unwrap();
    let (ann, ann_token) = service
        .world()
        .issue("ann", WorldScopes::GUEST)
        .await
        .unwrap();
    service
        .world()
        .chat(ann_token.clone(), "hello-ro")
        .await
        .unwrap();
    let export_path = exports.path().join("ro_world.idexport");
    export_world_to_file(&service, &key, &export_path)
        .await
        .unwrap();
    service.world().shutdown().await.unwrap();

    let mut registry = HostReplicaRegistry::open(replica_root.path()).unwrap();
    let placed = registry
        .place_from_export(None, &export_path, pinned, false)
        .await
        .unwrap();
    let active_dir = registry.active_data_dir("ro_world").unwrap();
    let journal_before = std::fs::read(active_dir.join("journal.jsonl")).unwrap();
    let dir_sidecar_before = std::fs::read(active_dir.join("directory.jsonl")).ok();

    let (replica, cursor) = registry
        .open_replica_handle("ro_world", WorldLimits::default(), RuntimeLimits::default())
        .await
        .unwrap();
    assert!(replica.is_read_only());
    assert_eq!(cursor, placed.cursor());
    assert_eq!(replica.replica_cursor(), Some(placed.cursor()));
    assert!(replica.replica_status().unwrap().is_replica);
    assert_eq!(
        replica.replica_status().unwrap().promotion_policy,
        PromotionPolicy::NeverPromote
    );

    let mut rx = replica.subscribe();
    let records_before = replica.records();

    // Reads succeed.
    assert_eq!(
        replica
            .snapshot(ann_token.clone())
            .await
            .unwrap()
            .current_sequence,
        1
    );
    replica.events_after(ann_token.clone(), 0).await.unwrap();
    replica.view(ann_token.clone()).await.unwrap();
    replica.metrics().await.unwrap();
    replica.policy().await.unwrap();
    replica
        .directory(Caller::default(), DirectoryAction::View, false)
        .await
        .unwrap();

    // Every mutator refuses.
    let err = |res: anyhow::Result<()>| format!("{res:?}");
    assert!(err(replica.chat(ann_token.clone(), "no").await.map(|_| ())).contains("read-only"));
    assert!(
        err(replica
            .input(ann_token.clone(), b"no".to_vec())
            .await
            .map(|_| ()))
        .contains("read-only")
    );
    assert!(err(replica.issue("bo", WorldScopes::GUEST).await.map(|_| ())).contains("read-only"));
    assert!(
        err(replica
            .attenuate(
                ann_token.clone(),
                WorldScopes::JOIN,
                CapabilityBounds::default(),
                "bo"
            )
            .await
            .map(|_| ()))
        .contains("read-only")
    );
    assert!(
        err(replica
            .delegate_to_friend(
                ann_token.clone(),
                "friend",
                WorldScopes::JOIN,
                CapabilityBounds::default(),
                "friend",
            )
            .await
            .map(|_| ()))
        .contains("read-only")
    );
    assert!(!replica.revoke(ann.id).await.unwrap());
    assert!(
        err(replica
            .bind_author_key(ann_token.clone(), [9; 32])
            .await
            .map(|_| ()))
        .contains("read-only")
    );
    assert!(
        err(replica
            .install_program("ab".repeat(32), 1, Box::new(CounterProgram { count: 0 }))
            .await
            .map(|_| ()))
        .contains("read-only")
    );
    assert!(
        err(replica
            .update_caps(vec!["chat.say".to_owned()], vec![])
            .await
            .map(|_| ()))
        .contains("read-only")
    );
    assert!(err(replica.set_caps_ceiling(vec![]).await.map(|_| ())).contains("read-only"));
    assert!(
        err(replica
            .set_execution_profile(WorldExecutionProfile::default())
            .await
            .map(|_| ()))
        .contains("read-only")
    );
    assert!(
        err(replica
            .set_isolation(Authority::Admin, Isolation::Unisolated)
            .await
            .map(|_| ()))
        .contains("read-only")
    );
    assert!(
        err(replica
            .set_cross_world_write(Authority::Admin, true)
            .await
            .map(|_| ()))
        .contains("read-only")
    );
    assert!(
        err(replica
            .force_cross_world_write(Authority::Admin)
            .await
            .map(|_| ()))
        .contains("read-only")
    );
    assert!(
        err(replica
            .set_file_scope(Authority::Admin, FileScope::Unrestricted, Some(true))
            .await
            .map(|_| ()))
        .contains("read-only")
    );
    assert!(
        err(replica
            .admin_schedule_at("sched".to_owned(), 1_700_000_000_000)
            .await
            .map(|_| ()))
        .contains("read-only")
    );
    assert!(
        err(replica
            .admin_cancel_schedule("sched".to_owned())
            .await
            .map(|_| ()))
        .contains("read-only")
    );
    assert!(
        replica
            .apply_directory_entry(DirectoryEntry::AccountKeyed {
                id: "01".repeat(32),
                name: "local write".to_owned(),
            })
            .await
            .is_err()
    );
    assert!(
        replica
            .directory(
                Caller::default(),
                DirectoryAction::SignUp {
                    name: "local write".to_owned(),
                },
                false,
            )
            .await
            .is_err()
    );
    assert!(replica.replication_feed().await.is_err());

    assert!(
        rx.try_recv().is_err(),
        "no events emitted on refused writes"
    );
    assert_eq!(replica.records(), records_before);
    replica.shutdown().await.unwrap();

    // On-disk files are byte-for-byte identical.
    assert_eq!(
        std::fs::read(active_dir.join("journal.jsonl")).unwrap(),
        journal_before
    );
    assert_eq!(
        std::fs::read(active_dir.join("directory.jsonl")).ok(),
        dir_sidecar_before
    );
}

// =============================================================================
// Group 4 — Structural Never-Promote & Explicit New-Writer Restore (#20628 Q3)
// =============================================================================

#[tokio::test]
async fn structural_never_promote_and_explicit_new_writer_restore_after_remove() {
    let writer_root = TempDir::new().unwrap();
    let replica_root = TempDir::new().unwrap();
    let exports = TempDir::new().unwrap();
    let key = signing_key(0x22);
    let pinned = key.verifying_key().to_bytes();

    let export_path = exports.path().join("q3.idexport");
    let (_, ann_token) = export_seeded_world(
        writer_root.path(),
        "q3_world",
        &key,
        &["first"],
        &export_path,
    )
    .await;

    let mut registry = HostReplicaRegistry::open(replica_root.path()).unwrap();
    let placed = registry
        .place_from_export(None, &export_path, pinned, false)
        .await
        .unwrap();
    let reg_bytes_before = std::fs::read(
        replica_root
            .path()
            .join(REPLICA_DIR_NAME)
            .join(REPLICA_REGISTRY_FILE),
    )
    .unwrap();

    // Direct in-place promotion MUST always fail with PromotionForbidden.
    let err = registry.promote("q3_world").unwrap_err();
    assert!(
        matches!(err, ReplicaError::PromotionForbidden { ref name, ref world_id } if name == "q3_world" && world_id == "q3_world"),
        "expected PromotionForbidden, got: {err:?}"
    );
    assert_eq!(
        std::fs::read(
            replica_root
                .path()
                .join(REPLICA_DIR_NAME)
                .join(REPLICA_REGISTRY_FILE)
        )
        .unwrap(),
        reg_bytes_before
    );
    assert!(!replica_root.path().join("host.json").exists());

    let (handle, _) = registry
        .open_replica_handle("q3_world", WorldLimits::default(), RuntimeLimits::default())
        .await
        .unwrap();
    assert!(handle.is_read_only());
    handle.shutdown().await.unwrap();

    // Recovery after operator fences old writer: remove replica, then explicit new-writer import.
    let removed = registry.remove("q3_world").unwrap();
    assert!(removed.removed);
    assert_eq!(removed.cursor, placed.cursor());

    import_into_root(replica_root.path(), &export_path, pinned, "ops")
        .await
        .unwrap();
    let (writer_svc, _) = open_in_root(replica_root.path(), "q3_world").await.unwrap();
    assert!(!writer_svc.world().is_read_only());
    assert_eq!(writer_svc.world().replica_cursor(), None);
    let ev = writer_svc
        .world()
        .chat(ann_token, "post-recovery".to_owned())
        .await
        .unwrap();
    assert_eq!(ev.sequence, placed.cursor().sequence + 1);
    writer_svc.world().shutdown().await.unwrap();
}

// =============================================================================
// Group 5 — Bidirectional Single-Writer Collisions, Reserved Name & Symlinks
// =============================================================================

#[tokio::test]
async fn bidirectional_writer_blocks_replica_placement_across_all_states() {
    let writer_root = TempDir::new().unwrap();
    let exports = TempDir::new().unwrap();
    let key = signing_key(0x33);
    let pinned = key.verifying_key().to_bytes();

    let export_path = exports.path().join("col.idexport");
    export_seeded_world(
        writer_root.path(),
        "col_world",
        &key,
        &["seed"],
        &export_path,
    )
    .await;

    // 1. Live world in host.json blocks placement (both direct name and custom alias on world_id!).
    {
        let root = TempDir::new().unwrap();
        import_into_root(root.path(), &export_path, pinned, "ops")
            .await
            .unwrap();
        let mut sup = Supervisor::open(root.path()).await.unwrap();
        sup.start("col_world", "ops").await.unwrap();
        let mut reg = HostReplicaRegistry::open(root.path()).unwrap();
        assert!(matches!(
            reg.place_from_export_with_host_file(sup.file(), None, &export_path, pinned, false)
                .await,
            Err(ReplicaError::WriterCollision { .. })
        ));
        // Custom alias still collides on verified world_id!
        assert!(matches!(
            reg.place_from_export_with_host_file(
                sup.file(),
                Some("col-alias"),
                &export_path,
                pinned,
                false
            )
            .await,
            Err(ReplicaError::WriterCollision { .. })
        ));
        assert_eq!(reg.list().unwrap().len(), 0);
        sup.shutdown().await.unwrap();
    }

    // 2. Asleep & Archived worlds in host.json block placement.
    {
        let root = TempDir::new().unwrap();
        import_into_root(root.path(), &export_path, pinned, "ops")
            .await
            .unwrap();
        let mut reg = HostReplicaRegistry::open(root.path()).unwrap();
        assert!(matches!(
            reg.place_from_export(None, &export_path, pinned, false)
                .await,
            Err(ReplicaError::WriterCollision { .. })
        ));
        let mut sup = Supervisor::open(root.path()).await.unwrap();
        sup.archive("col_world", "ops").unwrap();
        assert!(matches!(
            reg.place_from_export(Some("archived-alias"), &export_path, pinned, false)
                .await,
            Err(ReplicaError::WriterCollision { .. })
        ));
        sup.shutdown().await.unwrap();
    }

    // 3. Unadopted world directory on disk blocks placement.
    {
        let root = TempDir::new().unwrap();
        std::fs::create_dir_all(root.path().join("col_world")).unwrap();
        std::fs::write(root.path().join("col_world").join("journal.jsonl"), b"").unwrap();
        let mut reg = HostReplicaRegistry::open(root.path()).unwrap();
        assert!(matches!(
            reg.place_from_export(None, &export_path, pinned, false)
                .await,
            Err(ReplicaError::WriterCollision { .. })
        ));
    }

    // 3b. Unadopted aliased writer dir (<root>/alias_dir/journal.jsonl owning world_id)
    //     blocks replica placement even when host.json already exists for another world.
    {
        let root = TempDir::new().unwrap();
        let other_exp = exports.path().join("other-host-world.idexport");
        export_seeded_world(writer_root.path(), "other_w", &key, &["o1"], &other_exp).await;
        import_into_root(root.path(), &other_exp, pinned, "ops")
            .await
            .unwrap();
        assert!(root.path().join("host.json").is_file());

        let alias_dir = root.path().join("legacy_alias_dir");
        std::fs::create_dir_all(&alias_dir).unwrap();
        std::fs::write(
            alias_dir.join("journal.jsonl"),
            journal_entry_line(&JournalEntry::Created {
                world_id: "col_world".to_owned(),
                version: MAX_JOURNAL_VERSION,
            }),
        )
        .unwrap();

        let mut reg = HostReplicaRegistry::open(root.path()).unwrap();
        assert!(matches!(
            reg.place_from_export(None, &export_path, pinned, false)
                .await,
            Err(ReplicaError::WriterCollision { .. })
        ));
        assert!(matches!(
            reg.place_from_export(Some("col-alias-ro"), &export_path, pinned, false)
                .await,
            Err(ReplicaError::WriterCollision { .. })
        ));
    }

    // 4. Tombstoned world (#18856) blocks placement.
    {
        let root = TempDir::new().unwrap();
        append_world_tombstone(
            root.path(),
            &WorldTombstone {
                world: "col_world".to_owned(),
                at_secs: 1_700_000_000,
                journal_head: 100,
                journal_digest: "ab".repeat(32),
            },
        )
        .unwrap();
        let mut reg = HostReplicaRegistry::open(root.path()).unwrap();
        assert!(matches!(
            reg.place_from_export(Some("tomb-alias"), &export_path, pinned, false)
                .await,
            Err(ReplicaError::Tombstoned { .. })
        ));
    }

    // 5. Active migration source record (.migrations/<world>.json) blocks placement.
    {
        let mig_src = TempDir::new().unwrap();
        import_into_root(mig_src.path(), &export_path, pinned, "ops")
            .await
            .unwrap();
        let mig_bundle = exports.path().join("mig-src.idexport");
        prepare_offline(mig_src.path(), "col_world", &key, Some(&mig_bundle), "ops")
            .await
            .unwrap();
        // Remove host.json & world dir to isolate the .migrations/<world>.json check itself.
        std::fs::remove_dir_all(mig_src.path().join("col_world")).unwrap();
        std::fs::remove_file(mig_src.path().join("host.json")).unwrap();
        let mut reg = HostReplicaRegistry::open(mig_src.path()).unwrap();
        assert!(matches!(
            reg.place_from_export(None, &export_path, pinned, false)
                .await,
            Err(ReplicaError::ActiveMigrationCollision { .. })
        ));
    }

    // 6. Active migration target inbound marker (.migrations/<world>.inbound.json) blocks placement.
    {
        let mig_dst = TempDir::new().unwrap();
        write_inbound_marker(
            mig_dst.path(),
            &InboundMigrationMarker {
                version: MIGRATION_RECEIPT_VERSION,
                migration_id: "aa".repeat(16),
                world: "col_world".to_owned(),
                journal_digest: "bb".repeat(32),
                head_entries: 4,
                source_key: "cc".repeat(32),
                committed: false,
                at_secs: 1_700_000_000,
            },
        )
        .unwrap();
        let mut reg = HostReplicaRegistry::open(mig_dst.path()).unwrap();
        assert!(matches!(
            reg.place_from_export(None, &export_path, pinned, false)
                .await,
            Err(ReplicaError::ActiveMigrationCollision { .. })
        ));
    }
}

#[tokio::test]
async fn bidirectional_replica_blocks_writable_create_adopt_import_and_migration_without_orphans() {
    let writer_root = TempDir::new().unwrap();
    let target_root = TempDir::new().unwrap();
    let exports = TempDir::new().unwrap();
    let key = signing_key(0x44);
    let pinned = key.verifying_key().to_bytes();

    let alpha_exp = exports.path().join("alpha.idexport");
    export_seeded_world(writer_root.path(), "alpha", &key, &["a"], &alpha_exp).await;
    let beta_exp = exports.path().join("beta.idexport");
    export_seeded_world(writer_root.path(), "beta", &key, &["b"], &beta_exp).await;

    // Place direct ("alpha" -> "alpha") and aliased ("beta-ro" -> "beta").
    let mut reg = HostReplicaRegistry::open(target_root.path()).unwrap();
    reg.place_from_export(None, &alpha_exp, pinned, false)
        .await
        .unwrap();
    reg.place_from_export(Some("beta-ro"), &beta_exp, pinned, false)
        .await
        .unwrap();

    // 1. HostLifecycle::admit_create refuses both placement name and world_id.
    let lifecycle = HostLifecycle::open(target_root.path()).unwrap();
    assert!(lifecycle.admit_create("alpha").is_err());
    assert!(lifecycle.admit_create("beta").is_err());
    assert!(lifecycle.admit_create("beta-ro").is_err());

    // 2. HostFile::adopt, open_in_root, and HostFile::rebuild refuse direct AND aliased collisions.
    for colliding in ["alpha", "beta"] {
        let fake_dir = target_root.path().join(colliding);
        std::fs::create_dir_all(&fake_dir).unwrap();
        std::fs::write(
            fake_dir.join("journal.jsonl"),
            journal_entry_line(&JournalEntry::Created {
                world_id: colliding.to_owned(),
                version: MAX_JOURNAL_VERSION,
            }),
        )
        .unwrap();
        let mut file = HostFile::empty(target_root.path());
        assert!(file.adopt(target_root.path(), colliding, "ops").is_err());
        assert!(open_in_root(target_root.path(), colliding).await.is_err());
        let rebuild_err = HostFile::rebuild(target_root.path()).unwrap_err();
        assert!(
            format!("{rebuild_err:#}").contains("already in this data root"),
            "HostFile::rebuild must reject colliding dir {colliding:?}, got: {rebuild_err:#}"
        );
        std::fs::remove_dir_all(&fake_dir).unwrap();
    }
    // Aliased directory name whose Created.world_id collides with placed replica "beta-ro" -> "beta".
    {
        let aliased_dir = target_root.path().join("aliased-beta-dir");
        std::fs::create_dir_all(&aliased_dir).unwrap();
        std::fs::write(
            aliased_dir.join("journal.jsonl"),
            journal_entry_line(&JournalEntry::Created {
                world_id: "beta".to_owned(),
                version: MAX_JOURNAL_VERSION,
            }),
        )
        .unwrap();
        let rebuild_err = HostFile::rebuild(target_root.path()).unwrap_err();
        assert!(
            format!("{rebuild_err:#}").contains("already in this data root"),
            "HostFile::rebuild must reject aliased world_id dir, got: {rebuild_err:#}"
        );
        std::fs::remove_dir_all(&aliased_dir).unwrap();
    }

    // 3. import_into_root, HostLifecycle::import, and Supervisor::import ALL refuse
    //    AND leave ZERO orphan directory on disk!
    assert!(
        import_into_root(target_root.path(), &alpha_exp, pinned, "ops")
            .await
            .is_err()
    );
    assert!(!target_root.path().join("alpha").exists());
    assert!(
        import_into_root(target_root.path(), &beta_exp, pinned, "ops")
            .await
            .is_err()
    );
    assert!(!target_root.path().join("beta").exists());

    assert!(lifecycle.import(&alpha_exp, pinned, "ops").await.is_err());
    assert!(!target_root.path().join("alpha").exists());

    let mut sup = Supervisor::open(target_root.path()).await.unwrap();
    assert!(sup.import(&beta_exp, pinned, "ops").await.is_err());
    assert!(!target_root.path().join("beta").exists());
    sup.shutdown().await.unwrap();

    // 4. host_migration::apply_offline targeting root holding replica MUST return
    //    MigrationError::Collision, leave zero orphan dir, and keep replica untouched!
    let mig_src = TempDir::new().unwrap();
    import_into_root(mig_src.path(), &alpha_exp, pinned, "ops")
        .await
        .unwrap();
    let mig_bundle = exports.path().join("mig-alpha.idexport");
    let receipt = prepare_offline(mig_src.path(), "alpha", &key, Some(&mig_bundle), "ops")
        .await
        .unwrap();
    let mig_err = host_migration::apply_offline(target_root.path(), &receipt, "ops")
        .await
        .unwrap_err();
    assert!(
        matches!(mig_err, MigrationError::Collision { .. }),
        "expected MigrationError::Collision, got: {mig_err:?}"
    );
    assert!(!target_root.path().join("alpha").exists());
    assert!(
        host_migration::read_inbound_marker(target_root.path(), "alpha")
            .unwrap()
            .is_none()
    );
    assert_eq!(reg.status("alpha").unwrap().world_id(), "alpha");
}

#[tokio::test]
async fn reserved_name_path_traversal_and_unix_symlink_hardening() {
    let writer_root = TempDir::new().unwrap();
    let replica_root = TempDir::new().unwrap();
    let exports = TempDir::new().unwrap();
    let key = signing_key(0x55);
    let pinned = key.verifying_key().to_bytes();

    let export_path = exports.path().join("safe.idexport");
    export_seeded_world(
        writer_root.path(),
        "safe_world",
        &key,
        &["ok"],
        &export_path,
    )
    .await;

    // Reserved name .replicas blocked across HostLifecycle & HostFile.
    let lifecycle = HostLifecycle::open(replica_root.path()).unwrap();
    assert!(lifecycle.admit_create(REPLICA_DIR_NAME).is_err());

    // Invalid placement names all refused before touching .replicas/.
    let mut reg = HostReplicaRegistry::open(replica_root.path()).unwrap();
    let too_long = "a".repeat(129);
    for bad_name in [
        "",
        ".",
        "..",
        "../escape",
        "a/b",
        "a\\b",
        ".replicas",
        ".migrations",
        ".snapshots",
        ".hidden",
        "host.json",
        REPLICA_REGISTRY_FILE,
        "a\0b",
        too_long.as_str(),
    ] {
        let err = reg
            .place_from_export(Some(bad_name), &export_path, pinned, false)
            .await
            .unwrap_err();
        assert!(
            matches!(err, ReplicaError::InvalidName(_)),
            "expected InvalidName for {bad_name:?}, got {err:?}"
        );
    }
    assert!(!replica_root.path().join(REPLICA_DIR_NAME).exists());

    // After .replicas/registry.json exists on disk (even empty after remove),
    // a legitimate writable world named "registry.json" is NEVER falsely blocked.
    reg.place_from_export(None, &export_path, pinned, false)
        .await
        .unwrap();
    assert!(
        replica_root
            .path()
            .join(REPLICA_DIR_NAME)
            .join(REPLICA_REGISTRY_FILE)
            .is_file()
    );
    assert!(lifecycle.admit_create(REPLICA_REGISTRY_FILE).is_ok());
    reg.remove("safe_world").unwrap();
    assert!(
        replica_root
            .path()
            .join(REPLICA_DIR_NAME)
            .join(REPLICA_REGISTRY_FILE)
            .is_file()
    );
    assert!(lifecycle.admit_create(REPLICA_REGISTRY_FILE).is_ok());

    // Unix symlink refusal on .replicas, on .replicas/<name> placement, and on remove().
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;

        let outside = TempDir::new().unwrap();
        let sym_root = TempDir::new().unwrap();
        symlink(outside.path(), sym_root.path().join(REPLICA_DIR_NAME)).unwrap();
        assert!(matches!(
            HostReplicaRegistry::open(sym_root.path()),
            Err(ReplicaError::InvalidPath(_))
        ));

        let sym_place_root = TempDir::new().unwrap();
        std::fs::create_dir_all(sym_place_root.path().join(REPLICA_DIR_NAME)).unwrap();
        symlink(
            outside.path(),
            sym_place_root
                .path()
                .join(REPLICA_DIR_NAME)
                .join("safe_world"),
        )
        .unwrap();
        let mut sym_reg = HostReplicaRegistry::open(sym_place_root.path()).unwrap();
        assert!(matches!(
            sym_reg
                .place_from_export(None, &export_path, pinned, false)
                .await,
            Err(ReplicaError::InvalidPath(_))
        ));

        // remove() when .replicas/<name> is swapped for a symlink MUST fail with
        // InvalidPath WITHOUT mutating registry.json or deleting the symlink target.
        let sym_remove_root = TempDir::new().unwrap();
        let mut rem_reg = HostReplicaRegistry::open(sym_remove_root.path()).unwrap();
        rem_reg
            .place_from_export(None, &export_path, pinned, false)
            .await
            .unwrap();
        let reg_path = sym_remove_root
            .path()
            .join(REPLICA_DIR_NAME)
            .join(REPLICA_REGISTRY_FILE);
        let reg_bytes_before = std::fs::read(&reg_path).unwrap();
        let placement_dir = sym_remove_root
            .path()
            .join(REPLICA_DIR_NAME)
            .join("safe_world");
        std::fs::remove_dir_all(&placement_dir).unwrap();
        symlink(outside.path(), &placement_dir).unwrap();
        assert!(matches!(
            rem_reg.remove("safe_world"),
            Err(ReplicaError::InvalidPath(_))
        ));
        assert_eq!(std::fs::read(&reg_path).unwrap(), reg_bytes_before);
        assert!(outside.path().is_dir());
    }
}

// =============================================================================
// Group 6 — Atomic Refresh Safety Across All 7 Bad-Input Classes + Valid Advance
// =============================================================================

#[tokio::test]
async fn atomic_refresh_preserves_prior_replica_across_all_seven_bad_inputs_then_advances() {
    let writer_root = TempDir::new().unwrap();
    let other_writer_root = TempDir::new().unwrap();
    let forked_writer_root = TempDir::new().unwrap();
    let replica_root = TempDir::new().unwrap();
    let exports = TempDir::new().unwrap();

    let key = signing_key(0x66);
    let wrong_key = signing_key(0x77);
    let pinned = key.verifying_key().to_bytes();

    // Build writer world with 3 snapshots: C0 (short/regressed), C1 (initial placed), C2 (advanced).
    let wdir = writer_root.path().join("atomic_w");
    let (svc, _) = open_world(
        &wdir,
        "atomic_w",
        WorldLimits::default(),
        RuntimeLimits::default(),
        |handle| WorldService::new(handle, None),
    )
    .await
    .unwrap();
    let (_, ann) = svc.world().issue("ann", WorldScopes::GUEST).await.unwrap();
    let exp_c0 = exports.path().join("c0.idexport");
    export_world_to_file(&svc, &key, &exp_c0).await.unwrap();

    svc.world().chat(ann.clone(), "m1").await.unwrap();
    let exp_c1 = exports.path().join("c1.idexport");
    export_world_to_file(&svc, &key, &exp_c1).await.unwrap();

    svc.world().chat(ann.clone(), "m2").await.unwrap();
    svc.world().chat(ann, "m3").await.unwrap();
    let exp_c2 = exports.path().join("c2.idexport");
    export_world_to_file(&svc, &key, &exp_c2).await.unwrap();
    svc.world().shutdown().await.unwrap();

    // Separate world_id export.
    let exp_other = exports.path().join("other.idexport");
    export_seeded_world(
        other_writer_root.path(),
        "other_w",
        &key,
        &["x", "y"],
        &exp_other,
    )
    .await;

    // Diverged same-cursor history for "atomic_w" (same entries & sequence as C1, different chat payload!).
    let exp_forked = exports.path().join("forked.idexport");
    export_seeded_world(
        forked_writer_root.path(),
        "atomic_w",
        &key,
        &["DIFFERENT-PAYLOAD"],
        &exp_forked,
    )
    .await;

    // Place C1 initially.
    let mut reg = HostReplicaRegistry::open(replica_root.path()).unwrap();
    let placed_c1 = reg
        .place_from_export(None, &exp_c1, pinned, false)
        .await
        .unwrap();
    let reg_path = replica_root
        .path()
        .join(REPLICA_DIR_NAME)
        .join(REPLICA_REGISTRY_FILE);
    let placement_dir = replica_root.path().join(REPLICA_DIR_NAME).join("atomic_w");
    let gen1_journal = registry_active_journal(&reg, "atomic_w");
    let reg_bytes_c1 = std::fs::read(&reg_path).unwrap();
    let journal_bytes_c1 = std::fs::read(&gen1_journal).unwrap();

    // (a) Wrong pinned source key.
    let err_a = reg
        .place_from_export(None, &exp_c2, wrong_key.verifying_key().to_bytes(), true)
        .await
        .unwrap_err();
    assert!(matches!(err_a, ReplicaError::VerificationFailed(_)));

    // (b) Single bit-flip in payload/signature of C2.
    let mut flipped = std::fs::read(&exp_c2).unwrap();
    let flip_idx = flipped.len() - 10;
    flipped[flip_idx] ^= 0x01;
    let exp_flipped = exports.path().join("c2-flipped.idexport");
    std::fs::write(&exp_flipped, &flipped).unwrap();
    assert!(matches!(
        reg.place_from_export(None, &exp_flipped, pinned, true)
            .await,
        Err(ReplicaError::VerificationFailed(_))
    ));

    // (c) Truncated export file (cut mid-stream).
    let full_c2 = std::fs::read(&exp_c2).unwrap();
    let exp_trunc = exports.path().join("c2-trunc.idexport");
    std::fs::write(&exp_trunc, &full_c2[..full_c2.len() / 2]).unwrap();
    assert!(matches!(
        reg.place_from_export(None, &exp_trunc, pinned, true).await,
        Err(ReplicaError::VerificationFailed(_))
    ));

    // (d) Forged unsigned ExportManifest::journal_digest.
    let forged = full_c2.clone();
    let frame_len = u32::from_be_bytes(forged[0..4].try_into().unwrap()) as usize;
    let mut manifest_val: serde_json::Value =
        serde_json::from_slice(&forged[4..4 + frame_len]).unwrap();
    manifest_val["journal_digest"] = serde_json::json!("ff".repeat(32));
    let forged_manifest = serde_json::to_vec(&manifest_val).unwrap();
    let mut forged_file = Vec::new();
    forged_file.extend_from_slice(&u32::try_from(forged_manifest.len()).unwrap().to_be_bytes());
    forged_file.extend_from_slice(&forged_manifest);
    forged_file.extend_from_slice(&forged[4 + frame_len..]);
    let exp_bad_manifest = exports.path().join("c2-forged.idexport");
    std::fs::write(&exp_bad_manifest, &forged_file).unwrap();
    assert!(matches!(
        reg.place_from_export(None, &exp_bad_manifest, pinned, true)
            .await,
        Err(ReplicaError::VerificationFailed(_))
    ));

    // (e) Mismatched world_id.
    assert!(matches!(
        reg.place_from_export(Some("atomic_w"), &exp_other, pinned, true)
            .await,
        Err(ReplicaError::RefreshMismatch { .. })
    ));

    // (f) Regressed / shorter prefix C0 < C1 -> CursorRegression.
    assert!(matches!(
        reg.place_from_export(None, &exp_c0, pinned, true).await,
        Err(ReplicaError::CursorRegression { .. })
    ));

    // (g) Diverged same-cursor history -> DivergedHistory.
    assert!(matches!(
        reg.place_from_export(None, &exp_forked, pinned, true).await,
        Err(ReplicaError::DivergedHistory { .. })
    ));

    // Verify C1 is 100% byte-identical and zero debris remains after ALL 7 failures!
    assert_eq!(std::fs::read(&reg_path).unwrap(), reg_bytes_c1);
    assert_eq!(std::fs::read(&gen1_journal).unwrap(), journal_bytes_c1);
    assert_eq!(dir_entry_names(&placement_dir), vec!["gen-00000001"]);
    assert_eq!(reg.status("atomic_w").unwrap().cursor(), placed_c1.cursor());
    let (h1, c1_opened) = reg
        .open_replica_handle("atomic_w", WorldLimits::default(), RuntimeLimits::default())
        .await
        .unwrap();
    assert_eq!(c1_opened, placed_c1.cursor());
    h1.shutdown().await.unwrap();

    // (h) Valid newer prefix C2 > C1 succeeds atomically and cleans up gen-00000001.
    let placed_c2 = reg
        .place_from_export(None, &exp_c2, pinned, true)
        .await
        .unwrap();
    assert_eq!(placed_c2.generation, 2);
    assert_eq!(placed_c2.cursor().sequence, 3);
    assert!(placed_c2.cursor().entries > placed_c1.cursor().entries);
    assert_eq!(dir_entry_names(&placement_dir), vec!["gen-00000002"]);

    let (h2, c2_opened) = reg
        .open_replica_handle("atomic_w", WorldLimits::default(), RuntimeLimits::default())
        .await
        .unwrap();
    assert_eq!(c2_opened, placed_c2.cursor());
    assert_eq!(h2.replica_cursor(), Some(placed_c2.cursor()));
    h2.shutdown().await.unwrap();
}

fn registry_active_journal(reg: &HostReplicaRegistry, name: &str) -> std::path::PathBuf {
    reg.active_data_dir(name).unwrap().join("journal.jsonl")
}

// =============================================================================
// Group 6b — Direct Signed F12.13 Frame Batch Placement
// =============================================================================

#[tokio::test]
async fn place_from_signed_frames_direct_f12_13_batch_and_refresh() {
    let writer_tmp = TempDir::new().unwrap();
    let replica_root = TempDir::new().unwrap();
    let key = signing_key(0x88);
    let pinned = key.verifying_key().to_bytes();

    let wdir = writer_tmp.path().join("frames_w");
    let (svc, _) = open_world(
        &wdir,
        "frames_w",
        WorldLimits::default(),
        RuntimeLimits::default(),
        |handle| WorldService::new(handle, None),
    )
    .await
    .unwrap();
    let (_, ann) = svc.world().issue("ann", WorldScopes::GUEST).await.unwrap();
    svc.world().chat(ann.clone(), "f1").await.unwrap();
    svc.world().shutdown().await.unwrap();
    let j1 = std::fs::read(wdir.join("journal.jsonl")).unwrap();

    let (svc2, _) = open_world(
        &wdir,
        "frames_w",
        WorldLimits::default(),
        RuntimeLimits::default(),
        |handle| WorldService::new(handle, None),
    )
    .await
    .unwrap();
    svc2.world().chat(ann, "f2").await.unwrap();
    svc2.world().shutdown().await.unwrap();
    let j2 = std::fs::read(wdir.join("journal.jsonl")).unwrap();

    let nonce1 = [1u8; 16];
    let frames1 = build_signed_snapshot_frames("frames_w", &key, nonce1, &j1);
    let mut reg = HostReplicaRegistry::open(replica_root.path()).unwrap();
    let s1 = reg
        .place_from_signed_frames(
            Some("frames-ro"),
            "frames_w",
            pinned,
            nonce1,
            &frames1,
            false,
        )
        .unwrap();
    assert_eq!(s1.cursor().sequence, 1);

    // Tampered frame rejected and s1 preserved.
    let mut bad_frames = frames1.clone();
    bad_frames[0][20] ^= 0xff;
    assert!(matches!(
        reg.place_from_signed_frames(
            Some("frames-ro"),
            "frames_w",
            pinned,
            [2u8; 16],
            &bad_frames,
            true
        ),
        Err(ReplicaError::VerificationFailed(_))
    ));
    assert_eq!(reg.status("frames-ro").unwrap().cursor(), s1.cursor());

    // Valid newer frame batch advances cleanly.
    let nonce2 = [3u8; 16];
    let frames2 = build_signed_snapshot_frames("frames_w", &key, nonce2, &j2);
    let s2 = reg
        .place_from_signed_frames(
            Some("frames-ro"),
            "frames_w",
            pinned,
            nonce2,
            &frames2,
            true,
        )
        .unwrap();
    assert_eq!(s2.generation, 2);
    assert_eq!(s2.cursor().sequence, 2);

    let (handle, cursor) = reg
        .open_replica_handle(
            "frames-ro",
            WorldLimits::default(),
            RuntimeLimits::default(),
        )
        .await
        .unwrap();
    assert_eq!(cursor, s2.cursor());
    assert!(handle.is_read_only());
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn refresh_rejects_same_entries_sequence_divergence_header_regression_and_gen_overflow() {
    let replica_root = TempDir::new().unwrap();
    let key = signing_key(0x89);
    let pinned = key.verifying_key().to_bytes();
    let world_id = "refresh_edge_w";

    // Build initial journal with 4 entries: Created + Issued(ann) + Issued(bob) + Chat(seq=1).
    let base_dir = TempDir::new().unwrap();
    let (svc, _) = open_world(
        &base_dir.path().join(world_id),
        world_id,
        WorldLimits::default(),
        RuntimeLimits::default(),
        |handle| WorldService::new(handle, None),
    )
    .await
    .unwrap();
    let (_, ann) = svc.world().issue("ann", WorldScopes::GUEST).await.unwrap();
    let (_, _bob) = svc.world().issue("bob", WorldScopes::GUEST).await.unwrap();
    svc.world().chat(ann, "seq1").await.unwrap();
    svc.world().shutdown().await.unwrap();
    let raw_base_journal =
        std::fs::read(base_dir.path().join(world_id).join("journal.jsonl")).unwrap();
    let mut base_entries = parse_replica_journal(&raw_base_journal, world_id).unwrap();
    if let Some(JournalEntry::Created { version, .. }) = base_entries.first_mut() {
        *version = MAX_JOURNAL_VERSION;
    }
    let base_journal: Vec<u8> = base_entries.iter().flat_map(journal_entry_line).collect();
    let base_cursor = inspect_replica_cursor(world_id, &base_journal).unwrap();
    assert!(base_cursor.entries >= 4);
    assert_eq!(base_cursor.sequence, 1);
    assert_eq!(base_cursor.header_version, MAX_JOURNAL_VERSION);

    let mut reg = HostReplicaRegistry::open(replica_root.path()).unwrap();
    let frames_base = build_signed_snapshot_frames(world_id, &key, [1u8; 16], &base_journal);
    let placed = reg
        .place_from_signed_frames(None, world_id, pinned, [1u8; 16], &frames_base, false)
        .unwrap();
    assert_eq!(placed.cursor(), base_cursor);

    let reg_path = replica_root
        .path()
        .join(REPLICA_DIR_NAME)
        .join(REPLICA_REGISTRY_FILE);
    let gen1_journal = registry_active_journal(&reg, world_id);
    let reg_bytes_before = std::fs::read(&reg_path).unwrap();
    let journal_bytes_before = std::fs::read(&gen1_journal).unwrap();

    // 1. Same entries as base_cursor but HIGHER sequence (2): Created + Issued(ann) + Chat(1) + Chat(2).
    //    Must fail with DivergedHistory and leave prior replica byte-identical.
    let seq_div_dir = TempDir::new().unwrap();
    let (svc_div, _) = open_world(
        &seq_div_dir.path().join(world_id),
        world_id,
        WorldLimits::default(),
        RuntimeLimits::default(),
        |handle| WorldService::new(handle, None),
    )
    .await
    .unwrap();
    let (_, ann_div) = svc_div
        .world()
        .issue("ann", WorldScopes::GUEST)
        .await
        .unwrap();
    svc_div.world().chat(ann_div.clone(), "d1").await.unwrap();
    svc_div.world().chat(ann_div, "d2").await.unwrap();
    svc_div.world().shutdown().await.unwrap();
    let raw_div_journal =
        std::fs::read(seq_div_dir.path().join(world_id).join("journal.jsonl")).unwrap();
    let mut div_entries = parse_replica_journal(&raw_div_journal, world_id).unwrap();
    if let Some(JournalEntry::Created { version, .. }) = div_entries.first_mut() {
        *version = MAX_JOURNAL_VERSION;
    }
    let div_journal: Vec<u8> = div_entries.iter().flat_map(journal_entry_line).collect();
    let div_cursor = inspect_replica_cursor(world_id, &div_journal).unwrap();
    assert_eq!(div_cursor.entries, base_cursor.entries);
    assert_eq!(div_cursor.sequence, 2);
    assert_eq!(div_cursor.header_version, MAX_JOURNAL_VERSION);

    let frames_div = build_signed_snapshot_frames(world_id, &key, [2u8; 16], &div_journal);
    assert!(matches!(
        reg.place_from_signed_frames(None, world_id, pinned, [2u8; 16], &frames_div, true),
        Err(ReplicaError::DivergedHistory { .. })
    ));
    assert_eq!(std::fs::read(&reg_path).unwrap(), reg_bytes_before);
    assert_eq!(std::fs::read(&gen1_journal).unwrap(), journal_bytes_before);

    // 2. Regressed header_version (MAX_JOURNAL_VERSION - 1) with same entries & sequence.
    //    Must fail with CursorRegression and leave prior replica byte-identical.
    let mut parsed_entries = parse_replica_journal(&base_journal, world_id).unwrap();
    if let Some(JournalEntry::Created { version, .. }) = parsed_entries.first_mut() {
        *version = MAX_JOURNAL_VERSION - 1;
    }
    let regressed_journal: Vec<u8> = parsed_entries.iter().flat_map(journal_entry_line).collect();
    let regressed_cursor = inspect_replica_cursor(world_id, &regressed_journal).unwrap();
    assert_eq!(regressed_cursor.entries, base_cursor.entries);
    assert_eq!(regressed_cursor.sequence, 1);
    assert_eq!(regressed_cursor.header_version, MAX_JOURNAL_VERSION - 1);

    let frames_regressed =
        build_signed_snapshot_frames(world_id, &key, [3u8; 16], &regressed_journal);
    let reg_err = reg
        .place_from_signed_frames(None, world_id, pinned, [3u8; 16], &frames_regressed, true)
        .unwrap_err();
    assert!(
        matches!(reg_err, ReplicaError::CursorRegression { .. }),
        "expected CursorRegression on header_version downgrade, got: {reg_err:?}"
    );
    assert_eq!(std::fs::read(&reg_path).unwrap(), reg_bytes_before);
    assert_eq!(std::fs::read(&gen1_journal).unwrap(), journal_bytes_before);

    // 3. u64::MAX generation overflow must fail with CorruptRegistry without deleting active gen.
    let orig_reg_str = std::fs::read_to_string(&reg_path).unwrap();
    let max_gen_str = orig_reg_str.replacen(
        "\"generation\": 1",
        &format!("\"generation\": {}", u64::MAX),
        1,
    );
    let placement_dir = replica_root.path().join(REPLICA_DIR_NAME).join(world_id);
    let max_gen_dir = placement_dir.join(format!("gen-{:08}", u64::MAX));
    std::fs::rename(placement_dir.join("gen-00000001"), &max_gen_dir).unwrap();
    std::fs::write(&reg_path, max_gen_str).unwrap();

    let mut max_reg = HostReplicaRegistry::open(replica_root.path()).unwrap();
    assert!(matches!(
        max_reg.place_from_signed_frames(None, world_id, pinned, [4u8; 16], &frames_base, true),
        Err(ReplicaError::CorruptRegistry(_))
    ));
    assert_eq!(
        std::fs::read(max_gen_dir.join("journal.jsonl")).unwrap(),
        journal_bytes_before
    );
}

// =============================================================================
// Group 7 — Cold Restart Persistence & Fail-Closed Tamper Detection
// =============================================================================

#[tokio::test]
async fn cold_restart_reload_and_corrupt_or_tampered_persisted_state_fail_closed() {
    let writer_root = TempDir::new().unwrap();
    let replica_root = TempDir::new().unwrap();
    let exports = TempDir::new().unwrap();
    let key = signing_key(0x99);
    let pinned = key.verifying_key().to_bytes();

    let exp_a = exports.path().join("a.idexport");
    let exp_b = exports.path().join("b.idexport");
    export_seeded_world(writer_root.path(), "cold_a", &key, &["a1"], &exp_a).await;
    export_seeded_world(writer_root.path(), "cold_b", &key, &["b1", "b2"], &exp_b).await;

    let (status_a, status_b) = {
        let mut reg = HostReplicaRegistry::open(replica_root.path()).unwrap();
        let a = reg
            .place_from_export(None, &exp_a, pinned, false)
            .await
            .unwrap();
        let b = reg
            .place_from_export(Some("cold-b-ro"), &exp_b, pinned, false)
            .await
            .unwrap();
        (a, b)
    };

    // Cold restart reload from disk.
    let reopened = HostReplicaRegistry::open(replica_root.path()).unwrap();
    let list = reopened.list().unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(reopened.status("cold_a").unwrap(), status_a);
    assert_eq!(reopened.status("cold-b-ro").unwrap(), status_b);
    // Lookup by world_id also resolves aliased placement.
    assert_eq!(reopened.status("cold_b").unwrap(), status_b);

    // JSON-valid, cursor-preserving payload tamper of on-disk journal.jsonl MUST be
    // caught fail-closed by the BLAKE3 digest verification in open_replica_handle.
    let journal_a = reopened
        .active_data_dir("cold_a")
        .unwrap()
        .join("journal.jsonl");
    let orig_journal_str = std::fs::read_to_string(&journal_a).unwrap();
    let tampered_journal = orig_journal_str.replacen("\"a1\"", "\"a2\"", 1);
    assert_ne!(tampered_journal, orig_journal_str);
    assert_eq!(
        inspect_replica_cursor("cold_a", tampered_journal.as_bytes()).unwrap(),
        status_a.cursor()
    );
    std::fs::write(&journal_a, &tampered_journal).unwrap();
    let tamper_err = reopened
        .open_replica_handle("cold_a", WorldLimits::default(), RuntimeLimits::default())
        .await
        .unwrap_err();
    assert!(
        matches!(&tamper_err, ReplicaError::CorruptReplica { reason, .. } if reason.contains("digest")),
        "expected CorruptReplica mentioning digest, got: {tamper_err:?}"
    );
    std::fs::write(&journal_a, &orig_journal_str).unwrap();

    // Tampered registry.json cases (all fail closed with CorruptRegistry, zero panics).
    let reg_path = replica_root
        .path()
        .join(REPLICA_DIR_NAME)
        .join(REPLICA_REGISTRY_FILE);
    let orig_reg = std::fs::read_to_string(&reg_path).unwrap();

    // (1) is_replica: false
    let bad_flag = orig_reg.replacen("\"is_replica\": true", "\"is_replica\": false", 1);
    std::fs::write(&reg_path, bad_flag).unwrap();
    assert!(matches!(
        HostReplicaRegistry::open(replica_root.path()),
        Err(ReplicaError::CorruptRegistry(_))
    ));

    // (2) promotion_policy: "promote"
    let bad_policy = orig_reg.replacen(
        "\"promotion_policy\": \"never_promote\"",
        "\"promotion_policy\": \"promote\"",
        1,
    );
    std::fs::write(&reg_path, bad_policy).unwrap();
    assert!(matches!(
        HostReplicaRegistry::open(replica_root.path()),
        Err(ReplicaError::CorruptRegistry(_))
    ));

    // (3) truncated JSON
    std::fs::write(&reg_path, &orig_reg[..orig_reg.len() / 2]).unwrap();
    assert!(matches!(
        HostReplicaRegistry::open(replica_root.path()),
        Err(ReplicaError::CorruptRegistry(_))
    ));

    // Restore valid registry and confirm read_writer_head handles:
    // (a) normal writer journal, (b) live torn trailing incomplete line,
    // (c) aliased writer directory (dir_name != world_id), and (d) Unix symlink refusal.
    std::fs::write(&reg_path, orig_reg).unwrap();
    let head = read_writer_head(writer_root.path(), "cold_b").unwrap();
    let with_lag = HostReplicaRegistry::open(replica_root.path())
        .unwrap()
        .status_with_writer_head("cold-b-ro", Some(head.clone()))
        .unwrap();
    assert_eq!(with_lag.lag.unwrap().state, ReplicaLagState::CaughtUp);

    let writer_b_journal = writer_root.path().join("cold_b").join("journal.jsonl");
    let orig_b_bytes = std::fs::read(&writer_b_journal).unwrap();
    let mut torn_b_bytes = orig_b_bytes.clone();
    torn_b_bytes.extend_from_slice(b"{\"Chat\":{\"torn\":true");
    std::fs::write(&writer_b_journal, &torn_b_bytes).unwrap();
    let torn_head = read_writer_head(writer_root.path(), "cold_b").unwrap();
    assert_eq!(torn_head, head);
    std::fs::write(&writer_b_journal, &orig_b_bytes).unwrap();

    let aliased_writer_root = TempDir::new().unwrap();
    let aliased_dir = aliased_writer_root.path().join("disk_alias_dir");
    std::fs::create_dir_all(&aliased_dir).unwrap();
    std::fs::write(aliased_dir.join("journal.jsonl"), &orig_b_bytes).unwrap();
    let aliased_head = read_writer_head(aliased_writer_root.path(), "cold_b").unwrap();
    assert_eq!(aliased_head, head);

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;

        let sym_writer_root = TempDir::new().unwrap();
        let sym_wdir = sym_writer_root.path().join("cold_b");
        std::fs::create_dir_all(&sym_wdir).unwrap();
        symlink(&writer_b_journal, sym_wdir.join("journal.jsonl")).unwrap();
        assert!(matches!(
            read_writer_head(sym_writer_root.path(), "cold_b"),
            Err(ReplicaError::InvalidPath(_))
        ));
    }
}

// =============================================================================
// Group 8 — Hosted vs P2P Read Parity (#1240)
// =============================================================================

#[derive(Debug, PartialEq, Eq)]
struct ReplicaParityObservation {
    is_read_only: bool,
    cursor: ReplicaCursor,
    policy: WorldPolicy,
    directory_accounts: Vec<String>,
    directory_view_json: serde_json::Value,
    snapshot_seq: u64,
    snapshot_events: usize,
    snapshot_has_chat: bool,
    snapshot_has_input: bool,
    records: BTreeMap<String, serde_json::Value>,
    present_allowed: bool,
    friend_spectator_allowed: bool,
    new_spectator_allowed: bool,
    chat_refused: bool,
    input_refused: bool,
    issue_refused: bool,
    directory_write_refused: bool,
}

async fn observe_replica(
    handle: &WorldHandle,
    opened_cursor: ReplicaCursor,
    present_token: &JoinCapability,
    friend_token: &JoinCapability,
    new_token: &JoinCapability,
) -> ReplicaParityObservation {
    let policy = handle.policy().await.unwrap();
    let directory_outcome = handle
        .directory(Caller::default(), DirectoryAction::View, false)
        .await
        .unwrap();
    let mut directory_accounts: Vec<String> = directory_outcome
        .view
        .accounts
        .iter()
        .map(|account| account.name.clone())
        .collect();
    directory_accounts.sort();
    let directory_view_json = serde_json::to_value(&directory_outcome.view).unwrap();

    let snap = handle.snapshot(present_token.clone()).await.unwrap();
    let snapshot_has_chat = snap
        .events
        .iter()
        .any(|ev| matches!(&ev.kind, WorldEventKind::Chat(text) if text == "parity-msg"));
    let snapshot_has_input = snap
        .events
        .iter()
        .any(|ev| matches!(&ev.kind, WorldEventKind::Input(data) if data == b"parity-input"));
    let present_allowed = handle.participant_id(present_token.clone()).await.is_ok();
    let friend_spectator_allowed = handle.participant_id(friend_token.clone()).await.is_ok();
    let new_spectator_allowed = handle.participant_id(new_token.clone()).await.is_ok();
    let chat_refused = handle
        .chat(present_token.clone(), "blocked".to_owned())
        .await
        .is_err();
    let input_refused = handle
        .input(present_token.clone(), b"blocked".to_vec())
        .await
        .is_err();
    let issue_refused = handle.issue("nope", WorldScopes::JOIN).await.is_err();
    let directory_write_refused = handle
        .directory(
            Caller::default(),
            DirectoryAction::SignUp {
                name: "blocked".to_owned(),
            },
            false,
        )
        .await
        .is_err();
    ReplicaParityObservation {
        is_read_only: handle.is_read_only(),
        cursor: handle.replica_cursor().unwrap_or(opened_cursor),
        policy,
        directory_accounts,
        directory_view_json,
        snapshot_seq: snap.current_sequence,
        snapshot_events: snap.events.len(),
        snapshot_has_chat,
        snapshot_has_input,
        records: (*handle.records().1).clone(),
        present_allowed,
        friend_spectator_allowed,
        new_spectator_allowed,
        chat_refused,
        input_refused,
        issue_refused,
        directory_write_refused,
    }
}

fn assert_hosted_handle_staleness(
    handle: &WorldHandle,
    expected_cursor: ReplicaCursor,
    head_eq: &WriterHead,
    head_ahead: &WriterHead,
) {
    let status = handle.replica_status().unwrap();
    assert!(status.is_replica);
    assert_eq!(status.promotion_policy, PromotionPolicy::NeverPromote);
    assert_eq!(handle.replica_cursor(), Some(expected_cursor));
    assert_eq!(
        handle
            .replica_staleness_against(head_eq.clone())
            .unwrap()
            .lag
            .unwrap()
            .state,
        ReplicaLagState::CaughtUp
    );
    let behind = handle
        .replica_staleness_against(head_ahead.clone())
        .unwrap()
        .lag
        .unwrap();
    assert_eq!(behind.state, ReplicaLagState::Behind);
    assert_eq!(behind.lag_entries, 4);
}

#[tokio::test]
async fn hosted_vs_p2p_read_parity_ungated_and_policy_b_admission_lease() {
    let writer_root = TempDir::new().unwrap();
    let hosted_root = TempDir::new().unwrap();
    let p2p_dir = TempDir::new().unwrap();
    let key = signing_key(0xaa);
    let pinned = key.verifying_key().to_bytes();

    // Seed writer with real directory accounts ("Ann" and "Bo"), friendship,
    // friend-delegated spectator, present spectator, newcomer spectator,
    // both chat and input events, and an explicit WorldPolicy change.
    let wdir = writer_root.path().join("parity_w");
    let (owner_id, owner_token, present_token, new_token, ann_cred, bo_cred) = {
        let (svc, _) = open_world(
            &wdir,
            "parity_w",
            WorldLimits::default(),
            RuntimeLimits::default(),
            |handle| WorldService::new(handle, None),
        )
        .await
        .unwrap();
        let ann_cred = svc
            .directory(
                Caller::default(),
                DirectoryAction::SignUp {
                    name: "Ann".to_owned(),
                },
            )
            .await
            .unwrap()
            .credential
            .unwrap();
        let bo_cred = svc
            .directory(
                Caller::default(),
                DirectoryAction::SignUp {
                    name: "Bo".to_owned(),
                },
            )
            .await
            .unwrap()
            .credential
            .unwrap();
        let (owner, owner_token) = svc.world().issue("Ann", WorldScopes::ALL).await.unwrap();
        let (_, present_token) = svc
            .world()
            .issue("present", WorldScopes::GUEST)
            .await
            .unwrap();
        let (_, new_token) = svc
            .world()
            .issue("newcomer", WorldScopes::JOIN)
            .await
            .unwrap();
        svc.world().shutdown().await.unwrap();
        (
            owner.id,
            owner_token,
            present_token,
            new_token,
            ann_cred,
            bo_cred,
        )
    };

    // Verify Ann, friend Ann <-> Bo in directory.jsonl, and bind owner_token's subject to Ann.
    let (bo, subjects) = {
        let mut dir = Directory::open(&wdir.join("directory.jsonl")).unwrap();
        let ann = dir.account_for(&ann_cred).unwrap();
        let bo = dir.account_for(&bo_cred).unwrap();
        dir.verify_account(Actor::Server, &ann).unwrap();
        dir.request_friend(&ann_cred, &bo, "parity_w", 1).unwrap();
        dir.accept_friend(&bo_cred, &ann, "parity_w", 2).unwrap();

        let raw = std::fs::read(wdir.join("journal.jsonl")).unwrap();
        let mut entries = parse_replica_journal(&raw, "parity_w").unwrap();
        for entry in &mut entries {
            if let JournalEntry::Issued {
                participant,
                subject,
                ..
            } = entry
                && participant.id == owner_id
            {
                *subject = Some(ann.clone());
            }
        }
        let rewritten: Vec<u8> = entries.iter().flat_map(journal_entry_line).collect();
        std::fs::write(wdir.join("journal.jsonl"), rewritten).unwrap();
        (bo.clone(), BTreeSet::from([ann, bo]))
    };

    let (svc, _) = open_world(
        &wdir,
        "parity_w",
        WorldLimits::default(),
        RuntimeLimits::default(),
        |handle| WorldService::new(handle, None),
    )
    .await
    .unwrap();
    let (_, friend_token) = svc
        .world()
        .delegate_to_friend(
            owner_token,
            &bo,
            WorldScopes::JOIN,
            CapabilityBounds::default(),
            "Bo spectator",
        )
        .await
        .unwrap();
    let present_id = svc
        .world()
        .participant_id(present_token.clone())
        .await
        .unwrap();
    svc.world()
        .chat(present_token.clone(), "parity-msg")
        .await
        .unwrap();
    svc.world()
        .input(present_token.clone(), b"parity-input".to_vec())
        .await
        .unwrap();
    svc.world()
        .set_isolation(Authority::Admin, Isolation::Unisolated)
        .await
        .unwrap();
    let (directory_bytes, _) = svc.world().replica_sidecars(subjects).await.unwrap();
    assert!(
        !directory_bytes.is_empty(),
        "writer must export non-empty directory facts sidecar"
    );
    svc.world().shutdown().await.unwrap();

    // Append a genuine players-presence join entry at the verified cursor so
    // `present_id` is recorded present while `newcomer` and `friend` are not
    // (mirroring world/replica.rs's policy-B admission oracle).
    let mut journal_bytes = std::fs::read(wdir.join("journal.jsonl")).unwrap();
    journal_bytes.extend_from_slice(&journal_entry_line(&JournalEntry::System {
        event: WorldEvent {
            sequence: 0,
            participant_id: 0,
            kind: WorldEventKind::System {
                event: serde_json::json!({
                    "cap": "players",
                    "event": "joined",
                    "participant": {"id": present_id, "name": "present"}
                })
                .to_string(),
            },
        },
    }));
    let session_nonce = [0x5a; 16];
    let frames = build_signed_snapshot_frames_with_directory(
        "parity_w",
        &key,
        session_nonce,
        &journal_bytes,
        Some(&directory_bytes),
    );

    // P2P side: verify and persist signed journal + directory sidecar frames via DurableReceiver.
    let p2p_world_dir = p2p_dir.path().join("parity_w");
    {
        let mut receiver =
            id_worlds::world::DurableReceiver::open(&p2p_world_dir, "parity_w", pinned).unwrap();
        receiver.begin_session(session_nonce);
        for frame in &frames {
            receiver.accept_frame(frame).unwrap();
        }
    }

    // Hosted side: place the exact same signed frames via HostReplicaRegistry.
    let mut reg = HostReplicaRegistry::open(hosted_root.path()).unwrap();
    let hosted_status = reg
        .place_from_signed_frames(None, "parity_w", pinned, session_nonce, &frames, false)
        .unwrap();
    let hosted_data_dir = reg.active_data_dir("parity_w").unwrap();
    let hosted_journal_path = hosted_data_dir.join("journal.jsonl");
    let hosted_directory_path = hosted_data_dir.join("directory.jsonl");
    let p2p_journal_path = p2p_world_dir.join("journal.jsonl");
    let p2p_directory_path = p2p_world_dir.join("directory.jsonl");

    let hosted_journal_before = std::fs::read(&hosted_journal_path).unwrap();
    let p2p_journal_before = std::fs::read(&p2p_journal_path).unwrap();
    assert_eq!(hosted_journal_before, p2p_journal_before);
    let hosted_directory_before = std::fs::read(&hosted_directory_path).unwrap();
    let p2p_directory_before = std::fs::read(&p2p_directory_path).unwrap();
    assert_eq!(hosted_directory_before, directory_bytes);
    assert_eq!(hosted_directory_before, p2p_directory_before);

    let digest = journal_digest_bytes(&p2p_journal_before);
    let head_eq = WriterHead::from_cursor(hosted_status.cursor()).with_journal_digest(&digest);
    let head_ahead = WriterHead::new(
        hosted_status.cursor().entries + 4,
        Some(hosted_status.cursor().sequence + 2),
    );

    // Mode 1: Ungated parity (full read, snapshot, chat+input, policy, directory, mutation refusals).
    let (p2p_svc_ungated, _, p2p_cursor_ungated) = id_worlds::world_store::open_replica(
        &p2p_world_dir,
        "parity_w",
        pinned,
        WorldLimits::default(),
        RuntimeLimits::default(),
        |h| WorldService::new(h, None),
    )
    .await
    .unwrap();
    let (hosted_handle, hosted_cursor_ungated) = reg
        .open_replica_handle("parity_w", WorldLimits::default(), RuntimeLimits::default())
        .await
        .unwrap();
    assert_eq!(hosted_cursor_ungated, p2p_cursor_ungated);
    assert_hosted_handle_staleness(&hosted_handle, hosted_cursor_ungated, &head_eq, &head_ahead);
    let obs_p2p = observe_replica(
        p2p_svc_ungated.world(),
        p2p_cursor_ungated,
        &present_token,
        &friend_token,
        &new_token,
    )
    .await;
    let obs_hosted = observe_replica(
        &hosted_handle,
        hosted_cursor_ungated,
        &present_token,
        &friend_token,
        &new_token,
    )
    .await;
    assert_eq!(obs_hosted, obs_p2p);
    assert_eq!(obs_hosted.policy.isolation, Isolation::Unisolated);
    assert_eq!(obs_hosted.directory_accounts, vec!["Ann", "Bo"]);
    // Replica projects spectator scopes to JOIN: Input events appear in snapshot,
    // Chat events are projected out (no CHAT read scope), and current_sequence == 2
    // accounts for both the Chat (seq 1) and Input (seq 2) events identically on both sides.
    assert_eq!(obs_hosted.snapshot_seq, 2);
    assert!(!obs_hosted.snapshot_has_chat && obs_hosted.snapshot_has_input);
    assert!(
        obs_hosted.present_allowed
            && obs_hosted.friend_spectator_allowed
            && obs_hosted.new_spectator_allowed
    );
    assert!(
        obs_hosted.chat_refused
            && obs_hosted.input_refused
            && obs_hosted.issue_refused
            && obs_hosted.directory_write_refused
    );
    p2p_svc_ungated.world().shutdown().await.unwrap();
    hosted_handle.shutdown().await.unwrap();

    // Mode 2: Valid policy-B admission lease parity (full observation match).
    let now = now_unix_ms();
    let valid_lease = SignedAdmissionLease::issue("parity_w", &key, now, 3_600_000).unwrap();
    let (p2p_svc_valid, _, p2p_cursor_valid, p2p_store_valid) = open_replica_with_admission(
        &p2p_world_dir,
        "parity_w",
        pinned,
        WorldLimits::default(),
        RuntimeLimits::default(),
        |h| WorldService::new(h, None),
        Some(valid_lease.clone()),
        now,
    )
    .await
    .unwrap();
    let (hosted_handle_valid, hosted_cursor_valid, hosted_store_valid) = reg
        .open_replica_handle_with_admission(
            "parity_w",
            WorldLimits::default(),
            RuntimeLimits::default(),
            Some(valid_lease),
            now,
        )
        .await
        .unwrap();
    assert_eq!(hosted_cursor_valid, p2p_cursor_valid);
    assert_eq!(hosted_store_valid, p2p_store_valid);
    assert!(hosted_store_valid.admits_new_spectators);
    assert_hosted_handle_staleness(
        &hosted_handle_valid,
        hosted_cursor_valid,
        &head_eq,
        &head_ahead,
    );
    let obs_p2p_valid = observe_replica(
        p2p_svc_valid.world(),
        p2p_cursor_valid,
        &present_token,
        &friend_token,
        &new_token,
    )
    .await;
    let obs_hosted_valid = observe_replica(
        &hosted_handle_valid,
        hosted_cursor_valid,
        &present_token,
        &friend_token,
        &new_token,
    )
    .await;
    assert_eq!(obs_hosted_valid, obs_p2p_valid);
    assert!(
        obs_hosted_valid.present_allowed
            && obs_hosted_valid.friend_spectator_allowed
            && obs_hosted_valid.new_spectator_allowed
    );
    p2p_svc_valid.world().shutdown().await.unwrap();
    hosted_handle_valid.shutdown().await.unwrap();

    // Mode 3: Expired policy-B admission lease parity (full observation match;
    // present stays served, newcomer & non-present friend refused).
    let expired_lease =
        SignedAdmissionLease::issue("parity_w", &key, now.saturating_sub(7_200_000), 3_600_000)
            .unwrap();
    let (p2p_svc_exp, _, p2p_cursor_exp, p2p_store_exp) = open_replica_with_admission(
        &p2p_world_dir,
        "parity_w",
        pinned,
        WorldLimits::default(),
        RuntimeLimits::default(),
        |h| WorldService::new(h, None),
        Some(expired_lease.clone()),
        now,
    )
    .await
    .unwrap();
    let (hosted_handle_exp, hosted_cursor_exp, hosted_store_exp) = reg
        .open_replica_handle_with_admission(
            "parity_w",
            WorldLimits::default(),
            RuntimeLimits::default(),
            Some(expired_lease),
            now,
        )
        .await
        .unwrap();
    assert_eq!(hosted_cursor_exp, p2p_cursor_exp);
    assert_eq!(hosted_store_exp, p2p_store_exp);
    assert!(!hosted_store_exp.admits_new_spectators);
    assert_hosted_handle_staleness(&hosted_handle_exp, hosted_cursor_exp, &head_eq, &head_ahead);
    let obs_p2p_exp = observe_replica(
        p2p_svc_exp.world(),
        p2p_cursor_exp,
        &present_token,
        &friend_token,
        &new_token,
    )
    .await;
    let obs_hosted_exp = observe_replica(
        &hosted_handle_exp,
        hosted_cursor_exp,
        &present_token,
        &friend_token,
        &new_token,
    )
    .await;
    assert_eq!(obs_hosted_exp, obs_p2p_exp);
    assert!(obs_hosted_exp.present_allowed);
    assert!(!obs_hosted_exp.new_spectator_allowed);
    assert!(!obs_hosted_exp.friend_spectator_allowed);
    p2p_svc_exp.world().shutdown().await.unwrap();
    hosted_handle_exp.shutdown().await.unwrap();

    // Both journal.jsonl AND directory.jsonl remain byte-for-byte unchanged on both sides.
    assert_eq!(
        std::fs::read(&hosted_journal_path).unwrap(),
        hosted_journal_before
    );
    assert_eq!(
        std::fs::read(&p2p_journal_path).unwrap(),
        p2p_journal_before
    );
    assert_eq!(
        std::fs::read(&hosted_directory_path).unwrap(),
        hosted_directory_before
    );
    assert_eq!(
        std::fs::read(&p2p_directory_path).unwrap(),
        p2p_directory_before
    );
}

// =============================================================================
// Group 9 — Live ControlRequest::Replica* Dispatch (Unix)
// =============================================================================

#[cfg(unix)]
#[tokio::test]
async fn live_host_control_supervisor_and_node_control_replica_dispatch() {
    use std::sync::Arc;

    use id_worlds::host_control::{self, ControlRequest};
    use id_worlds::host_replica::HostedReplicaStatus;
    use id_worlds::node_control::NodeControl;
    use id_worlds::world::WorldCore;
    use id_worlds::world_hub::WorldHub;
    use id_worlds::world_session::encode_hex;

    let writer_root = TempDir::new().unwrap();
    let sup_root = TempDir::new().unwrap();
    let exports = TempDir::new().unwrap();
    let key = signing_key(0xbb);
    let source_hex = encode_hex(key.verifying_key().as_bytes());

    let wdir = writer_root.path().join("ctrl_w");
    let (svc, _) = open_world(
        &wdir,
        "ctrl_w",
        WorldLimits::default(),
        RuntimeLimits::default(),
        |handle| WorldService::new(handle, None),
    )
    .await
    .unwrap();
    let (_, ann) = svc.world().issue("ann", WorldScopes::GUEST).await.unwrap();
    svc.world().chat(ann.clone(), "c1").await.unwrap();
    let export_v1 = exports.path().join("ctrl-v1.idexport");
    let manifest_v1 = export_world_to_file(&svc, &key, &export_v1).await.unwrap();
    svc.world().chat(ann.clone(), "c2").await.unwrap();
    svc.world().chat(ann, "c3").await.unwrap();
    let export_v2 = exports.path().join("ctrl-v2.idexport");
    let manifest_v2 = export_world_to_file(&svc, &key, &export_v2).await.unwrap();
    svc.world().shutdown().await.unwrap();

    // 1. Supervisor control handler (place, duplicate refusal, refresh gen 1 -> 2, status, list, remove).
    let mut supervisor = Supervisor::open(sup_root.path()).await.unwrap();
    let place_resp = host_control::handle(
        &mut supervisor,
        ControlRequest::ReplicaPlace {
            name: Some("ctrl-ro".to_owned()),
            path: export_v1.clone(),
            source: source_hex.clone(),
            refresh: false,
        },
    )
    .await;
    assert!(place_resp.ok, "{place_resp:?}");
    let placed: HostedReplicaStatus = serde_json::from_value(place_resp.body.unwrap()).unwrap();
    assert_eq!(placed.name, "ctrl-ro");
    assert_eq!(placed.generation, 1);
    assert_eq!(placed.cursor().entries, manifest_v1.entries);

    let dup_resp = host_control::handle(
        &mut supervisor,
        ControlRequest::ReplicaPlace {
            name: Some("ctrl-ro".to_owned()),
            path: export_v1.clone(),
            source: source_hex.clone(),
            refresh: false,
        },
    )
    .await;
    assert!(
        !dup_resp.ok,
        "duplicate Supervisor ReplicaPlace must refuse"
    );

    let refresh_resp = host_control::handle(
        &mut supervisor,
        ControlRequest::ReplicaPlace {
            name: Some("ctrl-ro".to_owned()),
            path: export_v2.clone(),
            source: source_hex.clone(),
            refresh: true,
        },
    )
    .await;
    assert!(refresh_resp.ok, "{refresh_resp:?}");
    let refreshed: HostedReplicaStatus =
        serde_json::from_value(refresh_resp.body.unwrap()).unwrap();
    assert_eq!(refreshed.generation, 2);
    assert_eq!(refreshed.cursor().entries, manifest_v2.entries);
    assert_eq!(refreshed.cursor().sequence, 3);

    let status_resp = host_control::handle(
        &mut supervisor,
        ControlRequest::ReplicaStatus {
            name: "ctrl-ro".to_owned(),
            writer_entries: Some(manifest_v2.entries),
            writer_sequence: Some(3),
        },
    )
    .await;
    assert!(status_resp.ok, "{status_resp:?}");
    let status: HostedReplicaStatus = serde_json::from_value(status_resp.body.unwrap()).unwrap();
    assert_eq!(status.lag.unwrap().state, ReplicaLagState::CaughtUp);

    let list_resp = host_control::handle(&mut supervisor, ControlRequest::ReplicaList).await;
    assert!(list_resp.ok);
    let listed: Vec<HostedReplicaStatus> = serde_json::from_value(list_resp.body.unwrap()).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].generation, 2);

    let rem_resp = host_control::handle(
        &mut supervisor,
        ControlRequest::ReplicaRemove {
            name: "ctrl-ro".to_owned(),
        },
    )
    .await;
    assert!(rem_resp.ok);
    supervisor.shutdown().await.unwrap();

    // 2. NodeControl handler (place, duplicate refusal, refresh gen 1 -> 2, status with lag, list, remove).
    let nc_root = TempDir::new().unwrap();
    let host = Arc::new(HostLifecycle::open(nc_root.path()).unwrap());
    let dummy_core = WorldCore::new("dummy", WorldLimits::default()).unwrap();
    let hub = WorldHub::single(WorldService::new(WorldHandle::spawn(dummy_core), None));
    let control = NodeControl::new(hub, Arc::clone(&host), None);
    let nc_place = control
        .handle(ControlRequest::ReplicaPlace {
            name: None,
            path: export_v1.clone(),
            source: source_hex.clone(),
            refresh: false,
        })
        .await;
    assert!(nc_place.ok, "{nc_place:?}");
    let nc_placed: HostedReplicaStatus = serde_json::from_value(nc_place.body.unwrap()).unwrap();
    assert_eq!(nc_placed.generation, 1);

    let nc_dup = control
        .handle(ControlRequest::ReplicaPlace {
            name: None,
            path: export_v1,
            source: source_hex.clone(),
            refresh: false,
        })
        .await;
    assert!(!nc_dup.ok, "duplicate NodeControl ReplicaPlace must refuse");

    let nc_refresh = control
        .handle(ControlRequest::ReplicaPlace {
            name: None,
            path: export_v2,
            source: source_hex,
            refresh: true,
        })
        .await;
    assert!(nc_refresh.ok, "{nc_refresh:?}");
    let nc_refreshed: HostedReplicaStatus =
        serde_json::from_value(nc_refresh.body.unwrap()).unwrap();
    assert_eq!(nc_refreshed.generation, 2);
    assert_eq!(nc_refreshed.cursor().entries, manifest_v2.entries);
    assert_eq!(nc_refreshed.cursor().sequence, 3);

    let nc_status = control
        .handle(ControlRequest::ReplicaStatus {
            name: "ctrl_w".to_owned(),
            writer_entries: Some(manifest_v2.entries + 3),
            writer_sequence: Some(5),
        })
        .await;
    assert!(nc_status.ok, "{nc_status:?}");
    let nc_st: HostedReplicaStatus = serde_json::from_value(nc_status.body.unwrap()).unwrap();
    let nc_lag = nc_st.lag.unwrap();
    assert_eq!(nc_lag.state, ReplicaLagState::Behind);
    assert_eq!(nc_lag.lag_entries, 3);
    assert_eq!(nc_lag.behind_sequence, Some(2));

    let nc_list = control.handle(ControlRequest::ReplicaList).await;
    assert!(nc_list.ok);
    let nc_listed: Vec<HostedReplicaStatus> =
        serde_json::from_value(nc_list.body.unwrap()).unwrap();
    assert_eq!(nc_listed.len(), 1);
    assert_eq!(nc_listed[0].name, "ctrl_w");
    assert_eq!(nc_listed[0].generation, 2);

    let nc_rem = control
        .handle(ControlRequest::ReplicaRemove {
            name: "ctrl_w".to_owned(),
        })
        .await;
    assert!(nc_rem.ok, "{nc_rem:?}");
    let nc_rem_dup = control
        .handle(ControlRequest::ReplicaRemove {
            name: "ctrl_w".to_owned(),
        })
        .await;
    assert!(!nc_rem_dup.ok);
}
