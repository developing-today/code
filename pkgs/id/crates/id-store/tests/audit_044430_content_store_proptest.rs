//! Property-based tests for `id_store::content_store` (`ContentStore::ingest`,
//! `get`, `contains`, `read_range`, length/digest/limit rejections, and backend
//! corruption/mismatch detection).

use std::collections::BTreeMap;
use std::io::Cursor;
use std::sync::Mutex;

use futures_lite::StreamExt as _;
use futures_lite::future::block_on;
use id_core::id_shape::{ContentId, HashProfile, IdShapeError};
use id_store::content_store::{
    BlobBackend, ContentStore, ContentStoreConfig, ContentStoreError, DEFAULT_MAX_OBJECT_BYTES,
};
use iroh_blobs::Hash;
use proptest::prelude::*;

#[derive(Debug, Default)]
struct MemBackend {
    blobs: Mutex<BTreeMap<[u8; 32], Vec<u8>>>,
    tamper_read: bool,
    corrupt_commit_hash: bool,
}

impl BlobBackend for MemBackend {
    async fn has(&self, hash: Hash) -> Result<bool, anyhow::Error> {
        let guard = self
            .blobs
            .lock()
            .map_err(|_| anyhow::anyhow!("mutex poisoned"))?;
        Ok(guard.contains_key(hash.as_bytes()))
    }

    async fn read(&self, hash: Hash) -> Result<Option<Vec<u8>>, anyhow::Error> {
        let guard = self
            .blobs
            .lock()
            .map_err(|_| anyhow::anyhow!("mutex poisoned"))?;
        let held = guard.get(hash.as_bytes()).cloned();
        Ok(held.map(|mut bytes| {
            if self.tamper_read {
                bytes.push(0xAA);
            }
            bytes
        }))
    }

    async fn commit(&self, bytes: Vec<u8>) -> Result<Hash, anyhow::Error> {
        let hash = Hash::new(&bytes);
        let mut guard = self
            .blobs
            .lock()
            .map_err(|_| anyhow::anyhow!("mutex poisoned"))?;
        guard.insert(*hash.as_bytes(), bytes);
        if self.corrupt_commit_hash {
            let mut wrong = *hash.as_bytes();
            wrong[0] ^= 0xff;
            Ok(Hash::from_bytes(wrong))
        } else {
            Ok(hash)
        }
    }
}

fn content_id(bytes: &[u8]) -> Result<ContentId, TestCaseError> {
    ContentId::of_bytes(HashProfile::RawBlake3_256, bytes)
        .map_err(|e| TestCaseError::fail(format!("ContentId::of_bytes failed: {e}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `ContentStore::ingest` must store verified bytes, report `newly_stored`
    /// accurately on duplicate ingests, round-trip through `get`/`contains`,
    /// and serve exact byte slices through `read_range`.
    #[test]
    fn prop_ingest_get_contains_and_read_range(
        payload in proptest::collection::vec(any::<u8>(), 0..=2048),
        start in 0_usize..=2200,
        end in 0_usize..=2200,
    ) {
        let store = ContentStore::new(MemBackend::default(), ContentStoreConfig::default());
        let id = content_id(&payload)?;
        let len = payload.len() as u64;

        let Ok(first) = block_on(store.ingest(&id, len, Cursor::new(payload.as_slice()))) else {
            return Err(TestCaseError::fail("first ingest failed"));
        };
        prop_assert_eq!(first.id, id);
        prop_assert_eq!(first.bytes, len);
        prop_assert!(first.newly_stored);

        let Ok(second) = block_on(store.ingest(&id, len, Cursor::new(payload.as_slice()))) else {
            return Err(TestCaseError::fail("second ingest failed"));
        };
        prop_assert!(!second.newly_stored);

        let Ok(has) = block_on(store.contains(&id)) else {
            return Err(TestCaseError::fail("contains failed"));
        };
        prop_assert!(has);

        let Ok(got) = block_on(store.get(&id)) else {
            return Err(TestCaseError::fail("get failed"));
        };
        prop_assert_eq!(got.as_ref(), Some(&payload));

        let Ok(Some(mut stream)) = block_on(store.read_range(&id, start as u64, end as u64)) else {
            return Err(TestCaseError::fail("read_range returned None or Err"));
        };
        let mut collected = Vec::new();
        block_on(async {
            while let Some(chunk_res) = stream.next().await {
                if let Ok(chunk) = chunk_res {
                    collected.extend_from_slice(&chunk);
                }
            }
        });
        let expected_slice = if start >= end || start >= payload.len() {
            &[]
        } else {
            &payload[start..end.min(payload.len())]
        };
        prop_assert_eq!(collected.as_slice(), expected_slice);
    }

    /// `ContentStore::ingest` must reject over-limit, truncated, overlong, and
    /// digest-mismatched streams with the exact error class and commit nothing.
    #[test]
    fn prop_ingest_rejects_limit_truncated_overlong_and_mismatch(
        mut payload in proptest::collection::vec(any::<u8>(), 2..=256),
    ) {
        let len = payload.len() as u64;
        let id = content_id(&payload)?;

        // 1. Resource limit exceeded.
        let small_cfg = ContentStoreConfig {
            max_object_bytes: len - 1,
            ..ContentStoreConfig::default()
        };
        let limited = ContentStore::new(MemBackend::default(), small_cfg);
        let lim_err = block_on(limited.ingest(&id, len, Cursor::new(payload.as_slice())));
        prop_assert!(matches!(
            lim_err,
            Err(ContentStoreError::Rejected(IdShapeError::ResourceLimit { .. }))
        ), "expected Err");
        if let Err(e) = lim_err {
            prop_assert_eq!(e.class(), "resource_limit");
        }

        let store = ContentStore::new(MemBackend::default(), ContentStoreConfig::default());

        // 2. Truncated stream (declared > actual).
        let trunc = block_on(store.ingest(&id, len + 1, Cursor::new(payload.as_slice())));
        prop_assert!(matches!(trunc, Err(ContentStoreError::Truncated { .. })), "expected Err");
        if let Err(e) = trunc {
            prop_assert_eq!(e.class(), "truncated");
        }

        // 3. Overlong stream (declared < actual).
        let over = block_on(store.ingest(&id, len - 1, Cursor::new(payload.as_slice())));
        prop_assert!(matches!(over, Err(ContentStoreError::Overlong { .. })), "expected Err");
        if let Err(e) = over {
            prop_assert_eq!(e.class(), "overlong");
        }

        // 4. Digest mismatch.
        payload[0] ^= 0x01;
        let mismatch = block_on(store.ingest(&id, len, Cursor::new(payload.as_slice())));
        prop_assert!(matches!(
            mismatch,
            Err(ContentStoreError::Rejected(IdShapeError::DigestMismatch))
        ));
        if let Err(e) = mismatch {
            prop_assert_eq!(e.class(), "digest_mismatch");
        }

        // Nothing was committed on any rejection.
        let Ok(has) = block_on(store.contains(&id)) else {
            return Err(TestCaseError::fail("contains failed"));
        };
        prop_assert!(!has);
    }

    /// `ContentStore` must detect backend hash mismatch on commit and corrupt
    /// bytes on `get`.
    #[test]
    fn prop_backend_mismatch_and_corrupt_read_detection(
        payload in proptest::collection::vec(any::<u8>(), 1..=256),
    ) {
        let id = content_id(&payload)?;
        let len = payload.len() as u64;

        let bad_commit = ContentStore::new(
            MemBackend {
                corrupt_commit_hash: true,
                ..MemBackend::default()
            },
            ContentStoreConfig::default(),
        );
        let cm_err = block_on(bad_commit.ingest(&id, len, Cursor::new(payload.as_slice())));
        prop_assert!(matches!(cm_err, Err(ContentStoreError::BackendMismatch { .. })), "expected Err");

        let tamper_store = ContentStore::new(
            MemBackend {
                tamper_read: true,
                ..MemBackend::default()
            },
            ContentStoreConfig::default(),
        );
        let Ok(_) = block_on(tamper_store.ingest(&id, len, Cursor::new(payload.as_slice()))) else {
            return Err(TestCaseError::fail("ingest into tamper_store failed"));
        };
        let get_err = block_on(tamper_store.get(&id));
        prop_assert!(matches!(get_err, Err(ContentStoreError::Corrupt)));
        prop_assert_eq!(DEFAULT_MAX_OBJECT_BYTES, 1 << 30);
    }
}
