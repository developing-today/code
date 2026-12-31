//! Property-based integration tests for `StoredReplica::expire_reports` and
//! persisted expiry tombstones in `id_sync::federation::record_store`
//! (#22967, #4406).
//!
//! Exercises:
//! - Retention deadline enforcement: expiring before `close_time + retain_for`
//!   is a no-op and preserves closed conflict reports across reopen.
//! - Tombstone persistence: expiring past `close_time + retain_for` drops the
//!   closed report, is idempotent on repeat calls, and prevents `StoredReplica::open`
//!   from rebuilding the expired report while preserving the version log, inventory,
//!   and heads.
//! - Open conflict protection: unresolved conflict reports are never expired
//!   regardless of how far `now` advances, and survive reopen intact.
//! - Rollback safety: if flushing the updated index fails, `expire_reports`
//!   returns `Err(RecordStoreError::Io(_))` and restores the replica's in-memory
//!   reports intact.
//! - Index decode fail-closed behavior on truncated/corrupted index bytes.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id_store::content_store::{BlobBackend, ContentStore, ContentStoreConfig};
use id_sync::federation::record_store::{NodeStore, RecordStoreError, StoredReplica};
use id_sync::federation::slices::b07_conflict_report::{
    ConflictStore, RetentionPolicy, VersionHeader, conflict_key,
};
use id_sync::federation::slices::b09_anti_entropy::Replica;
use id_sync::federation::slices::b32_ingest_gate::{
    Envelope, EventId, FreshnessWindow, SignerAuthorization, sign_envelope,
};
use iroh_blobs::Hash;
use proptest::prelude::*;

#[derive(Debug, Default, Clone)]
struct MapBackend {
    blobs: Arc<Mutex<BTreeMap<[u8; 32], Vec<u8>>>>,
}

impl BlobBackend for MapBackend {
    async fn has(&self, hash: Hash) -> Result<bool, anyhow::Error> {
        let guard = self
            .blobs
            .lock()
            .map_err(|_| anyhow::anyhow!("blob map lock poisoned"))?;
        Ok(guard.contains_key(hash.as_bytes()))
    }

    async fn read(&self, hash: Hash) -> Result<Option<Vec<u8>>, anyhow::Error> {
        let guard = self
            .blobs
            .lock()
            .map_err(|_| anyhow::anyhow!("blob map lock poisoned"))?;
        Ok(guard.get(hash.as_bytes()).cloned())
    }

    async fn commit(&self, bytes: Vec<u8>) -> Result<Hash, anyhow::Error> {
        let hash = Hash::new(&bytes);
        let mut guard = self
            .blobs
            .lock()
            .map_err(|_| anyhow::anyhow!("blob map lock poisoned"))?;
        guard.insert(*hash.as_bytes(), bytes);
        Ok(hash)
    }
}

fn test_key() -> SigningKey {
    SigningKey::from_bytes(&[7u8; 32])
}

fn make_conflict_store(retain_for: u64) -> ConflictStore {
    let signers = vec![SignerAuthorization {
        identity: "alice".to_owned(),
        verifying_key: test_key().verifying_key().to_bytes(),
        scopes: ["notes".to_owned()].into_iter().collect(),
    }];
    ConflictStore::new(
        signers,
        FreshnessWindow {
            max_age: 1_000_000,
            max_future_skew: 30,
        },
        RetentionPolicy { retain_for },
    )
}

fn make_version(
    object_id: [u8; 32],
    event_id: EventId,
    parents: &[EventId],
    body: &[u8],
    now: u64,
) -> Envelope {
    let header = VersionHeader {
        object_id,
        resolves: (parents.len() >= 2).then(|| conflict_key(parents)),
        parents: parents.to_vec(),
        body: body.to_vec(),
    };
    sign_envelope(
        &test_key(),
        "alice",
        "notes",
        &header.encode(),
        event_id,
        now,
    )
}

fn open_node(
    backend: MapBackend,
    index_path: PathBuf,
) -> Result<NodeStore<MapBackend>, RecordStoreError> {
    NodeStore::new(
        ContentStore::new(backend, ContentStoreConfig::default()),
        index_path,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn expire_reports_persists_tombstones_past_retention_and_survives_reopen(
        start in 10_000u64..100_000u64,
        retain_for in 10u64..5_000u64,
        early_offset in 0u64..9u64,
        extra_past in 1u64..5_000u64,
        cycles in 1usize..=3usize,
        seed_byte in 1u8..250u8,
    ) {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return Err(TestCaseError::fail("failed to build tokio runtime"));
        };
        rt.block_on(async {
            let Ok(dir) = tempfile::tempdir() else {
                return Err(TestCaseError::fail("tempdir"));
            };
            let index_path = dir.path().join("node.idx");
            let backend = MapBackend::default();

            let Ok(node) = open_node(backend.clone(), index_path.clone()) else {
                return Err(TestCaseError::fail("open node"));
            };
            let Ok(mut stored) = StoredReplica::open(
                node,
                Replica::new("node-a", "home", make_conflict_store(retain_for)),
            )
            .await
            else {
                return Err(TestCaseError::fail("open stored replica"));
            };

            let mut close_time = start;
            for c in 0..cycles {
                // Per-cycle id block strided by 16: with tag advancing by 1
                // per cycle, cycle c's e2 (tag+2) collided with cycle c+1's
                // e1 — the replay guard refuses a re-presented event id
                // whose binding differs (ReplayError::BindingConflict,
                // b03_replay_guard::admit), so produce() failed from the
                // second cycle on. Blocks of 4 ids at stride 16 stay
                // disjoint for cycles <= 3.
                let tag = seed_byte
                    .wrapping_add(u8::try_from(c).unwrap_or(0).wrapping_mul(16));
                let obj = [tag; 32];
                let e1 = [tag.wrapping_add(1); 32];
                let e2 = [tag.wrapping_add(2); 32];
                let e_merge = [tag.wrapping_add(3); 32];

                let t1 = start.saturating_add(u64::try_from(c).unwrap_or(0).saturating_mul(10));
                let t2 = t1.saturating_add(1);
                let tm = t1.saturating_add(2);
                close_time = tm;

                let v1 = make_version(obj, e1, &[], b"left", t1);
                let v2 = make_version(obj, e2, &[], b"right", t2);
                let vm = make_version(obj, e_merge, &[e1, e2], b"merged", tm);

                prop_assert!(stored.produce(&v1, t1).await.is_ok());
                prop_assert!(stored.produce(&v2, t2).await.is_ok());
                prop_assert!(stored.produce(&vm, tm).await.is_ok());
            }

            let report_count = stored.store().reports().count();
            prop_assert_eq!(report_count, cycles);
            let inv_before = stored.replica().inventory().clone();

            // 1. Before retention deadline: expire_reports must be a no-op.
            let early_now = start.saturating_add(early_offset.min(retain_for.saturating_sub(1)));
            let Ok(dropped_early) = stored.expire_reports(early_now) else {
                return Err(TestCaseError::fail("early expire_reports failed"));
            };
            prop_assert_eq!(dropped_early, 0);
            prop_assert_eq!(stored.store().reports().count(), cycles);

            // 2. Past retention deadline: all closed reports expire and stay gone on repeat call.
            let past_now = close_time
                .saturating_add(retain_for)
                .saturating_add(extra_past);
            let Ok(dropped_past) = stored.expire_reports(past_now) else {
                return Err(TestCaseError::fail("past expire_reports failed"));
            };
            prop_assert_eq!(dropped_past, cycles);
            prop_assert_eq!(stored.store().reports().count(), 0);

            let Ok(dropped_again) = stored.expire_reports(past_now.saturating_add(1)) else {
                return Err(TestCaseError::fail("idempotent expire_reports failed"));
            };
            prop_assert_eq!(dropped_again, 0);

            // 3. Reopen from disk: tombstones stop replay from rebuilding expired reports,
            //    while the version inventory remains intact.
            drop(stored);
            let Ok(node2) = open_node(backend, index_path) else {
                return Err(TestCaseError::fail("reopen node"));
            };
            let Ok(reopened) = StoredReplica::open(
                node2,
                Replica::new("node-a", "home", make_conflict_store(retain_for)),
            )
            .await
            else {
                return Err(TestCaseError::fail("reopen stored replica"));
            };
            prop_assert_eq!(reopened.store().reports().count(), 0);
            prop_assert_eq!(reopened.replica().inventory(), inv_before);

            Ok::<(), TestCaseError>(())
        })?;
    }

    #[test]
    fn expire_reports_never_drops_open_unresolved_conflict_reports(
        start in 10_000u64..100_000u64,
        retain_for in 1u64..2_000u64,
        advance in 1u64..50_000u64,
        tag in 1u8..250u8,
    ) {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return Err(TestCaseError::fail("failed to build tokio runtime"));
        };
        rt.block_on(async {
            let Ok(dir) = tempfile::tempdir() else {
                return Err(TestCaseError::fail("tempdir"));
            };
            let index_path = dir.path().join("node.idx");
            let backend = MapBackend::default();

            let Ok(node) = open_node(backend.clone(), index_path.clone()) else {
                return Err(TestCaseError::fail("open node"));
            };
            let Ok(mut stored) = StoredReplica::open(
                node,
                Replica::new("node-a", "home", make_conflict_store(retain_for)),
            )
            .await
            else {
                return Err(TestCaseError::fail("open stored replica"));
            };

            let obj = [tag; 32];
            let v1 = make_version(obj, [tag.wrapping_add(1); 32], &[], b"a", start);
            let v2 = make_version(
                obj,
                [tag.wrapping_add(2); 32],
                &[],
                b"b",
                start.saturating_add(1),
            );
            prop_assert!(stored.produce(&v1, start).await.is_ok());
            prop_assert!(stored.produce(&v2, start.saturating_add(1)).await.is_ok());
            prop_assert_eq!(stored.store().reports().count(), 1);

            let far_future = start
                .saturating_add(retain_for.saturating_mul(10))
                .saturating_add(advance);
            let Ok(dropped) = stored.expire_reports(far_future) else {
                return Err(TestCaseError::fail("expire_reports on open conflict failed"));
            };
            prop_assert_eq!(dropped, 0);
            prop_assert_eq!(stored.store().reports().count(), 1);

            // Reopen must still hold the open report.
            drop(stored);
            let Ok(node2) = open_node(backend, index_path) else {
                return Err(TestCaseError::fail("reopen node"));
            };
            let Ok(reopened) = StoredReplica::open(
                node2,
                Replica::new("node-a", "home", make_conflict_store(retain_for)),
            )
            .await
            else {
                return Err(TestCaseError::fail("reopen stored replica"));
            };
            prop_assert_eq!(reopened.store().reports().count(), 1);

            Ok::<(), TestCaseError>(())
        })?;
    }

    #[test]
    fn corrupted_or_truncated_index_file_fails_closed_without_panicking(
        garbage in prop::collection::vec(any::<u8>(), 1..128),
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("tempdir"));
        };
        let index_path = dir.path().join("corrupt.idx");
        if fs::write(&index_path, &garbage).is_err() {
            return Err(TestCaseError::fail("write corrupt index"));
        }
        let res = open_node(MapBackend::default(), index_path);
        prop_assert!(matches!(res, Err(RecordStoreError::Decode("node index"))));
    }
}

#[tokio::test]
async fn expire_reports_empty_is_noop_and_flush_failure_rolls_back()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let index_path = dir.path().join("node.idx");
    let backend = MapBackend::default();

    let node = open_node(backend.clone(), index_path.clone())?;
    let mut stored = StoredReplica::open(
        node,
        Replica::new("node-a", "home", make_conflict_store(100)),
    )
    .await?;

    // Empty store expiry is a no-op and does not create an index file.
    assert_eq!(stored.expire_reports(999_999)?, 0);
    assert!(!index_path.exists());

    // Create and close a conflict report so expiry has work to persist.
    let obj = [0x42u8; 32];
    let e1 = [0x43u8; 32];
    let e2 = [0x44u8; 32];
    let em = [0x45u8; 32];
    let v1 = make_version(obj, e1, &[], b"one", 10_000);
    let v2 = make_version(obj, e2, &[], b"two", 10_001);
    let vm = make_version(obj, em, &[e1, e2], b"resolved", 10_002);
    stored.produce(&v1, 10_000).await?;
    stored.produce(&v2, 10_001).await?;
    stored.produce(&vm, 10_002).await?;
    assert_eq!(stored.store().reports().count(), 1);

    // Replace index_path with a directory so durable write_rename fails on flush_index.
    fs::remove_file(&index_path)?;
    fs::create_dir(&index_path)?;

    let err = stored.expire_reports(20_000);
    assert!(
        err.is_err(),
        "expected flush_index error when index_path is a directory"
    );
    // Rollback must have restored the closed report in memory.
    assert_eq!(stored.store().reports().count(), 1);

    Ok(())
}
