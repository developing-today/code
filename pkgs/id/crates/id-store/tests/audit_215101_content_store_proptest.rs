//! Property-based tests for `id_store::content_store::ContentStore` ingest, corruption, and range invariants.
//!
//! Producer audit batch: 2026-12-25T21:51:01Z (Refs #4405, #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;
use std::sync::Mutex;

use futures_lite::{StreamExt as _, future::block_on};
use id_core::id_shape::ParsePolicy;
use id_store::content_id::raw_content_id;
use id_store::content_store::{
    BlobBackend, ContentStore, ContentStoreConfig, ContentStoreError, DEFAULT_MAX_OBJECT_BYTES,
};
use iroh_blobs::Hash;
use proptest::prelude::*;

#[derive(Default)]
struct MemBackend {
    blobs: Mutex<BTreeMap<Hash, Vec<u8>>>,
}

impl MemBackend {
    fn corrupt(&self, hash: Hash, replacement: Vec<u8>) {
        self.blobs.lock().unwrap().insert(hash, replacement);
    }
}

impl BlobBackend for MemBackend {
    async fn has(&self, hash: Hash) -> Result<bool, anyhow::Error> {
        Ok(self.blobs.lock().unwrap().contains_key(&hash))
    }

    async fn read(&self, hash: Hash) -> Result<Option<Vec<u8>>, anyhow::Error> {
        Ok(self.blobs.lock().unwrap().get(&hash).cloned())
    }

    async fn commit(&self, bytes: Vec<u8>) -> Result<Hash, anyhow::Error> {
        let hash = Hash::new(&bytes);
        self.blobs.lock().unwrap().insert(hash, bytes);
        Ok(hash)
    }
}

proptest! {
    #[test]
    fn ingest_get_contains_roundtrip_and_idempotence(
        payload in prop::collection::vec(any::<u8>(), 0..=4096),
    ) {
        let store = ContentStore::new(MemBackend::default(), ContentStoreConfig::default());
        let id = raw_content_id(&payload);
        let len = payload.len() as u64;

        block_on(async {
            prop_assert!(!store.contains(&id).await.unwrap());
            prop_assert!(store.get(&id).await.unwrap().is_none());

            let first = store.ingest(&id, len, payload.as_slice()).await.unwrap();
            prop_assert_eq!(first.id, id);
            prop_assert_eq!(first.bytes, len);
            prop_assert!(first.newly_stored);
            prop_assert!(store.contains(&id).await.unwrap());
            prop_assert_eq!(store.get(&id).await.unwrap(), Some(payload.clone()));

            // Re-ingesting the same verified bytes reports newly_stored == false.
            let second = store.ingest(&id, len, payload.as_slice()).await.unwrap();
            prop_assert!(!second.newly_stored);
            Ok(())
        })?;
    }

    #[test]
    fn truncated_and_overlong_streams_never_commit(
        payload in prop::collection::vec(any::<u8>(), 1..=1024),
    ) {
        let store = ContentStore::new(MemBackend::default(), ContentStoreConfig::default());
        let id = raw_content_id(&payload);
        let len = payload.len() as u64;

        block_on(async {
            let trunc = store.ingest(&id, len + 1, payload.as_slice()).await.unwrap_err();
            prop_assert_eq!(trunc.class(), "truncated");
            prop_assert!(matches!(trunc, ContentStoreError::Truncated { declared, received } if declared == len + 1 && received == len), "expected Truncated with declared/received lengths");
            prop_assert!(!store.contains(&id).await.unwrap());

            let over = store.ingest(&id, len - 1, payload.as_slice()).await.unwrap_err();
            prop_assert_eq!(over.class(), "overlong");
            prop_assert!(matches!(over, ContentStoreError::Overlong { declared } if declared == len - 1), "expected Overlong with declared length");
            prop_assert!(!store.contains(&id).await.unwrap());
            Ok(())
        })?;
    }

    #[test]
    fn digest_mismatch_resource_limit_and_corruption_are_rejected(
        payload in prop::collection::vec(any::<u8>(), 1..=512),
        flip_idx in any::<usize>(),
    ) {
        let len = payload.len() as u64;
        let id = raw_content_id(&payload);
        let mut bad = payload.clone();
        let idx = flip_idx % bad.len();
        bad[idx] ^= 0xFF;

        block_on(async {
            let store = ContentStore::new(MemBackend::default(), ContentStoreConfig::default());
            let err = store.ingest(&id, len, bad.as_slice()).await.unwrap_err();
            prop_assert_eq!(err.class(), "digest_mismatch");
            prop_assert!(!store.contains(&id).await.unwrap());

            // Enforcing max_object_bytes < len rejects before reading.
            let tight_cfg = ContentStoreConfig {
                policy: ParsePolicy::ALL,
                max_object_bytes: len - 1,
            };
            let tight = ContentStore::new(MemBackend::default(), tight_cfg);
            let lim = tight.ingest(&id, len, payload.as_slice()).await.unwrap_err();
            prop_assert_eq!(lim.class(), "resource_limit");

            // Backend corruption is caught by ContentStore::get.
            store.ingest(&id, len, payload.as_slice()).await.unwrap();
            store.backend().corrupt(Hash::new(&payload), bad);
            let corrupt = store.get(&id).await.unwrap_err();
            prop_assert_eq!(corrupt.class(), "corrupt");
            prop_assert!(matches!(corrupt, ContentStoreError::Corrupt));
            Ok(())
        })?;
    }

    #[test]
    fn read_range_matches_exact_slice_for_arbitrary_bounds(
        payload in prop::collection::vec(any::<u8>(), 0..=1024),
        start in 0u64..=1200u64,
        end in 0u64..=1200u64,
    ) {
        let store = ContentStore::new(MemBackend::default(), ContentStoreConfig::default());
        let id = raw_content_id(&payload);
        let len = payload.len() as u64;

        block_on(async {
            store.ingest(&id, len, payload.as_slice()).await.unwrap();
            let mut stream = store.read_range(&id, start, end).await.unwrap().unwrap();
            let mut collected = Vec::new();
            while let Some(chunk) = stream.next().await {
                collected.extend_from_slice(&chunk.unwrap());
            }
            let expected: &[u8] = if start >= end || start >= len {
                &[]
            } else {
                let s = usize::try_from(start).unwrap();
                let e = usize::try_from(end.min(len)).unwrap();
                &payload[s..e]
            };
            prop_assert_eq!(collected.as_slice(), expected);
            Ok(())
        })?;
    }
}

#[test]
fn default_max_object_bytes_is_one_gib() {
    assert_eq!(DEFAULT_MAX_OBJECT_BYTES, 1 << 30);
}
