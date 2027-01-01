//! Property-based tests for `id_sync::federation::record_store::NodeStore`:
//! empty initialization, admission-order version persistence, report upsert/remove/re-put,
//! corrupted index rejection, and missing-content failure detection.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use id_store::content_store::{BlobBackend, ContentStore, ContentStoreConfig};
use id_sync::federation::record_store::{NodeStore, RecordStoreError, VersionRecord};
use id_sync::federation::slices::b07_conflict_report::{
    ConflictReport, ReportStatus, StoredReport, VersionRef,
};
use id_sync::federation::slices::b32_ingest_gate::{Envelope, IngressPath, payload_digest};
use iroh_blobs::Hash;
use proptest::prelude::*;

#[derive(Debug, Clone, Default)]
struct MemBlobs {
    blobs: Arc<Mutex<BTreeMap<[u8; 32], Vec<u8>>>>,
}

impl MemBlobs {
    fn clear(&self) {
        self.blobs.lock().expect("lock mem blobs").clear();
    }
}

impl BlobBackend for MemBlobs {
    async fn has(&self, hash: Hash) -> Result<bool, anyhow::Error> {
        Ok(self
            .blobs
            .lock()
            .expect("lock mem blobs")
            .contains_key(hash.as_bytes()))
    }

    async fn read(&self, hash: Hash) -> Result<Option<Vec<u8>>, anyhow::Error> {
        Ok(self
            .blobs
            .lock()
            .expect("lock mem blobs")
            .get(hash.as_bytes())
            .cloned())
    }

    async fn commit(&self, bytes: Vec<u8>) -> Result<Hash, anyhow::Error> {
        let hash = Hash::new(&bytes);
        self.blobs
            .lock()
            .expect("lock mem blobs")
            .insert(*hash.as_bytes(), bytes);
        Ok(hash)
    }
}

fn block_on<F: std::future::Future>(fut: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("build current-thread runtime")
        .block_on(fut)
}

fn sample_version(
    event_id: [u8; 32],
    payload: Vec<u8>,
    source: String,
    admitted_at: u64,
) -> VersionRecord {
    let digest = payload_digest(&payload);
    VersionRecord {
        envelope: Envelope {
            signer: "alice".to_owned(),
            verifying_key: [7u8; 32],
            signature: Some([9u8; 64]),
            scope: "notes".to_owned(),
            payload,
            payload_digest: digest,
            event_id,
            issued_at: admitted_at.saturating_sub(1),
        },
        path: IngressPath::Internal,
        source,
        admitted_at,
    }
}

fn sample_stored_report(object_id: [u8; 32], status: ReportStatus) -> StoredReport {
    let make_ref = |event_id: [u8; 32], signer: &str| VersionRef {
        event_id,
        object_id,
        parents: vec![[1u8; 32]],
        resolves: None,
        signer: signer.to_owned(),
        verifying_key: [5u8; 32],
        path: IngressPath::Internal,
        source: "peer-a".to_owned(),
        scope: "notes".to_owned(),
        issued_at: 1_000,
        body_digest: [2u8; 32],
        body_len: 16,
    };
    StoredReport {
        report: ConflictReport {
            object_id,
            versions: vec![make_ref([3u8; 32], "alice"), make_ref([4u8; 32], "bob")],
            base: vec![[1u8; 32]],
            scopes: vec!["notes".to_owned()],
            policy_digest: [6u8; 32],
            detected_at: 1_001,
            expires_at: 4_601,
            supersedes: None,
        },
        status,
    }
}

proptest! {
    #[test]
    fn node_store_preserves_version_order_and_report_lifecycle(
        ids in prop::collection::vec(any::<[u8; 32]>(), 1..=6),
        payload in prop::collection::vec(any::<u8>(), 0..=48),
        source in "[a-z0-9_-]{1,12}",
        base_time in 10u64..100_000,
        object_id in any::<[u8; 32]>(),
        resolver_id in any::<[u8; 32]>(),
    ) {
        let dir = tempfile::tempdir().expect("tempdir");
        let index_path = dir.path().join("node.index");
        let backend = MemBlobs::default();
        let content = ContentStore::new(backend.clone(), ContentStoreConfig::default());
        let mut store = NodeStore::new(content, index_path).expect("open fresh NodeStore");

        // Fresh store starts empty.
        let (v0, r0) = block_on(store.load()).expect("load empty");
        prop_assert!(v0.is_empty());
        prop_assert!(r0.is_empty());

        // Appending versions preserves exact admission order on load.
        let expected_versions: Vec<VersionRecord> = ids
            .iter()
            .enumerate()
            .map(|(i, id)| sample_version(*id, payload.clone(), source.clone(), base_time + i as u64))
            .collect();
        for rec in &expected_versions {
            block_on(store.append_version(rec)).expect("append_version");
        }
        let (loaded_versions, _) = block_on(store.load()).expect("load versions");
        prop_assert_eq!(loaded_versions, expected_versions);

        // put_report inserts, overwrites status for the same report id, remove_report drops it,
        // and a subsequent put_report restores it.
        let open_report = sample_stored_report(object_id, ReportStatus::Open);
        let report_id = open_report.report.report_id();
        block_on(store.put_report(&open_report)).expect("put open report");
        let (_, r1) = block_on(store.load()).expect("load open report");
        prop_assert_eq!(r1, vec![open_report.clone()]);

        let resolved_report = sample_stored_report(
            object_id,
            ReportStatus::Resolved {
                by: resolver_id,
                at: base_time + 50,
            },
        );
        prop_assert_eq!(resolved_report.report.report_id(), report_id);
        block_on(store.put_report(&resolved_report)).expect("overwrite report status");
        let (_, r2) = block_on(store.load()).expect("load resolved report");
        prop_assert_eq!(r2, vec![resolved_report.clone()]);

        store.remove_report(&report_id);
        let (_, r3) = block_on(store.load()).expect("load after remove");
        prop_assert!(r3.is_empty());

        block_on(store.put_report(&open_report)).expect("re-insert after remove");
        let (_, r4) = block_on(store.load()).expect("load after re-insert");
        prop_assert_eq!(r4, vec![open_report]);

        // Clearing backing blobs causes load() to fail closed with MissingContent.
        backend.clear();
        let err = block_on(store.load()).expect_err("missing content fails load");
        prop_assert!(matches!(err, RecordStoreError::MissingContent(_)));
    }

    #[test]
    fn node_store_rejects_corrupted_index_bytes(
        garbage in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        let dir = tempfile::tempdir().expect("tempdir");
        let index_path = dir.path().join("bad.index");
        std::fs::write(&index_path, &garbage).expect("write garbage index");
        let content = ContentStore::new(MemBlobs::default(), ContentStoreConfig::default());
        prop_assert!(NodeStore::new(content, index_path).is_err());
    }
}
