//! Integration contract tests for `id_store::content_store` (Batch 78, Refs #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::io::Cursor;

use id_store::content_id::raw_content_id;
use id_store::content_store::{ContentStore, ContentStoreConfig, DEFAULT_MAX_OBJECT_BYTES};
use iroh_blobs::store::mem::MemStore;

#[tokio::test]
async fn ingest_dedup_get_and_mismatch_rejection() {
    assert_eq!(DEFAULT_MAX_OBJECT_BYTES, 1 << 30);

    let cfg = ContentStoreConfig::default();
    assert_eq!(cfg.max_object_bytes, DEFAULT_MAX_OBJECT_BYTES);

    let mem = MemStore::new();
    let store = ContentStore::new(mem.blobs().clone(), cfg);
    assert_eq!(store.config(), cfg);

    let payload = b"immutable-batch78-payload";
    let cid = raw_content_id(payload);
    assert!(!store.contains(&cid).await.unwrap());
    assert_eq!(store.get(&cid).await.unwrap(), None);

    let first = store
        .ingest(&cid, payload.len() as u64, Cursor::new(payload))
        .await
        .unwrap();
    assert_eq!(first.id, cid);
    assert_eq!(first.bytes, payload.len() as u64);
    assert!(first.newly_stored);

    assert!(store.contains(&cid).await.unwrap());
    assert_eq!(
        store.get(&cid).await.unwrap().as_deref(),
        Some(payload.as_slice())
    );

    // Second ingest of identical content deduplicates.
    let second = store
        .ingest(&cid, payload.len() as u64, Cursor::new(payload))
        .await
        .unwrap();
    assert!(!second.newly_stored);

    // Digest mismatch must be refused and report a stable error class.
    let wrong_cid = raw_content_id(b"different-bytes");
    let err = store
        .ingest(&wrong_cid, payload.len() as u64, Cursor::new(payload))
        .await
        .unwrap_err();
    assert!(!err.class().is_empty());
    assert!(!store.contains(&wrong_cid).await.unwrap());
}
