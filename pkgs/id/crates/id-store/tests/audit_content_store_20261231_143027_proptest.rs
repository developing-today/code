//! Property-based audit tests for `id_store::content_store`.
//!
//! Covers `ContentStoreConfig` defaults, `ContentStore::ingest` and
//! `ContentStore::ingest_stream` verified round-trips and idempotency,
//! `ContentStore::read_range` boundary slicing, fail-closed rejection of
//! truncated, overlong, digest-mismatched, and over-limit streams without
//! committing to the backend, `ContentStoreError::Corrupt` detection on
//! tampered backend reads, and `ContentStoreError::BackendMismatch` detection.

use std::collections::HashMap;
use std::io;
use std::sync::Mutex;

use futures_lite::StreamExt as _;
use id_core::id_shape::{ContentId, HashProfile, IdShapeError, ParsePolicy};
use id_store::content_store::{
    BlobBackend, ContentStore, ContentStoreConfig, ContentStoreError, DEFAULT_MAX_OBJECT_BYTES,
};
use iroh_blobs::Hash;
use proptest::prelude::*;

#[derive(Default)]
struct MemBackend {
    blobs: Mutex<HashMap<Hash, Vec<u8>>>,
    override_commit_hash: Option<Hash>,
}

impl MemBackend {
    fn insert_raw(&self, hash: Hash, bytes: Vec<u8>) -> Result<(), anyhow::Error> {
        let mut guard = self
            .blobs
            .lock()
            .map_err(|_| anyhow::anyhow!("mutex poisoned"))?;
        guard.insert(hash, bytes);
        Ok(())
    }
}

impl BlobBackend for MemBackend {
    async fn has(&self, hash: Hash) -> Result<bool, anyhow::Error> {
        let guard = self
            .blobs
            .lock()
            .map_err(|_| anyhow::anyhow!("mutex poisoned"))?;
        Ok(guard.contains_key(&hash))
    }

    async fn read(&self, hash: Hash) -> Result<Option<Vec<u8>>, anyhow::Error> {
        let guard = self
            .blobs
            .lock()
            .map_err(|_| anyhow::anyhow!("mutex poisoned"))?;
        Ok(guard.get(&hash).cloned())
    }

    async fn commit(&self, bytes: Vec<u8>) -> Result<Hash, anyhow::Error> {
        let hash = self
            .override_commit_hash
            .unwrap_or_else(|| Hash::new(&bytes));
        let mut guard = self
            .blobs
            .lock()
            .map_err(|_| anyhow::anyhow!("mutex poisoned"))?;
        guard.insert(hash, bytes);
        Ok(hash)
    }
}

fn content_id_of(bytes: &[u8]) -> ContentId {
    ContentId::new(HashProfile::RawBlake3_256, *blake3::hash(bytes).as_bytes())
}

fn block_on<F: std::future::Future>(future: F) -> io::Result<F::Output> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    Ok(rt.block_on(future))
}

#[test]
fn default_config_matches_documented_constants() {
    assert_eq!(DEFAULT_MAX_OBJECT_BYTES, 1 << 30);
    let cfg = ContentStoreConfig::default();
    assert_eq!(cfg.max_object_bytes, DEFAULT_MAX_OBJECT_BYTES);
    assert_eq!(cfg.policy, ParsePolicy::ALL);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn ingest_and_ingest_stream_roundtrip_and_are_idempotent(
        payload in proptest::collection::vec(any::<u8>(), 0..=4096),
    ) {
        let cid = content_id_of(&payload);
        let declared_len = u64::try_from(payload.len()).unwrap_or(u64::MAX);

        let outcome = block_on(async {
            let store = ContentStore::new(MemBackend::default(), ContentStoreConfig::default());

            let first = store
                .ingest(&cid, declared_len, io::Cursor::new(payload.as_slice()))
                .await?;
            let present = store.contains(&cid).await?;
            let fetched = store.get(&cid).await?;

            let second = store
                .ingest_stream(&cid, declared_len, io::Cursor::new(payload.as_slice()))
                .await?;

            Ok::<_, ContentStoreError>((first, present, fetched, second))
        });

        prop_assert!(outcome.is_ok(), "runtime failed: {:?}", outcome);
        if let Ok(inner) = outcome {
            prop_assert!(inner.is_ok(), "store operation failed: {:?}", inner);
            if let Ok((first, present, fetched, second)) = inner {
                prop_assert!(first.newly_stored);
                prop_assert_eq!(first.id, cid);
                prop_assert_eq!(first.bytes, declared_len);
                prop_assert!(present);
                prop_assert_eq!(fetched.as_deref(), Some(payload.as_slice()));
                prop_assert!(!second.newly_stored);
                prop_assert_eq!(second.id, cid);
                prop_assert_eq!(second.bytes, declared_len);
            }
        }
    }

    #[test]
    fn read_range_matches_exact_slice_across_arbitrary_bounds(
        payload in proptest::collection::vec(any::<u8>(), 0..=2048),
        start in 0u64..=2500,
        end_exclusive in 0u64..=2500,
    ) {
        let cid = content_id_of(&payload);
        let declared_len = u64::try_from(payload.len()).unwrap_or(u64::MAX);
        let absent_cid = ContentId::new(HashProfile::RawBlake3_256, [0xA5u8; 32]);

        let outcome = block_on(async {
            let store = ContentStore::new(MemBackend::default(), ContentStoreConfig::default());
            store
                .ingest(&cid, declared_len, io::Cursor::new(payload.as_slice()))
                .await?;

            let absent = store.read_range(&absent_cid, start, end_exclusive).await?;
            let mut stream_opt = store.read_range(&cid, start, end_exclusive).await?;
            let mut collected = Vec::new();
            if let Some(ref mut stream) = stream_opt {
                while let Some(chunk_res) = stream.next().await {
                    let chunk = chunk_res.map_err(ContentStoreError::Io)?;
                    collected.extend_from_slice(&chunk);
                }
            }
            Ok::<_, ContentStoreError>((absent.is_none(), stream_opt.is_some(), collected))
        });

        prop_assert!(outcome.is_ok());
        if let Ok(Ok((absent_none, present_some, collected))) = outcome {
            prop_assert!(absent_none);
            prop_assert!(present_some);
            let total = payload.len();
            let s = usize::try_from(start).unwrap_or(usize::MAX);
            let e = usize::try_from(end_exclusive).unwrap_or(usize::MAX).min(total);
            let expected = if s >= e || s >= total {
                &[] as &[u8]
            } else {
                payload.get(s..e).unwrap_or(&[])
            };
            prop_assert_eq!(collected.as_slice(), expected);
        }
    }

    #[test]
    fn ingest_rejects_truncated_overlong_and_digest_mismatch_without_committing(
        payload in proptest::collection::vec(any::<u8>(), 1..=1024),
        extra in proptest::collection::vec(any::<u8>(), 1..=64),
        cut_seed in any::<usize>(),
    ) {
        let cid = content_id_of(&payload);
        let declared_len = u64::try_from(payload.len()).unwrap_or(u64::MAX);
        let cut = cut_seed % payload.len();
        let cut_u64 = u64::try_from(cut).unwrap_or(0);

        let mut overlong_bytes = payload.clone();
        overlong_bytes.extend_from_slice(&extra);

        let mut bad_digest = *cid.digest();
        bad_digest[0] ^= 0xFF;
        let bad_cid = ContentId::new(HashProfile::RawBlake3_256, bad_digest);

        let outcome = block_on(async {
            let store = ContentStore::new(MemBackend::default(), ContentStoreConfig::default());

            let trunc_err = store
                .ingest(&cid, declared_len, io::Cursor::new(payload.get(..cut).unwrap_or(&[])))
                .await
                .err();
            let over_err = store
                .ingest_stream(&cid, declared_len, io::Cursor::new(overlong_bytes.as_slice()))
                .await
                .err();
            let mismatch_err = store
                .ingest(&bad_cid, declared_len, io::Cursor::new(payload.as_slice()))
                .await
                .err();

            let stored_good = store.contains(&cid).await.unwrap_or(true);
            let stored_bad = store.contains(&bad_cid).await.unwrap_or(true);
            (trunc_err, over_err, mismatch_err, stored_good, stored_bad)
        });

        prop_assert!(outcome.is_ok());
        if let Ok((trunc_err, over_err, mismatch_err, stored_good, stored_bad)) = outcome {
            let trunc_ok = matches!(
                trunc_err,
                Some(ContentStoreError::Truncated { declared, received })
                    if declared == declared_len && received == cut_u64
            );
            prop_assert!(trunc_ok);
            prop_assert_eq!(trunc_err.as_ref().map(ContentStoreError::class), Some("truncated"));

            let over_ok = matches!(
                over_err,
                Some(ContentStoreError::Overlong { declared }) if declared == declared_len
            );
            prop_assert!(over_ok);
            prop_assert_eq!(over_err.as_ref().map(ContentStoreError::class), Some("overlong"));

            prop_assert!(matches!(
                mismatch_err,
                Some(ContentStoreError::Rejected(IdShapeError::DigestMismatch))
            ));
            prop_assert_eq!(
                mismatch_err.as_ref().map(ContentStoreError::class),
                Some("digest_mismatch")
            );

            prop_assert!(!stored_good);
            prop_assert!(!stored_bad);
        }
    }

    #[test]
    fn ingest_enforces_max_object_bytes_limit_before_reading(
        max_object_bytes in 0u64..=1024,
        excess in 1u64..=1024,
    ) {
        let declared_len = max_object_bytes.saturating_add(excess);
        let cid = ContentId::new(HashProfile::RawBlake3_256, [0x11u8; 32]);
        let cfg = ContentStoreConfig {
            policy: ParsePolicy::ALL,
            max_object_bytes,
        };

        let outcome = block_on(async {
            let store = ContentStore::new(MemBackend::default(), cfg);
            let sync_err = store.ingest(&cid, declared_len, io::empty()).await.err();
            let async_err = store
                .ingest_stream(&cid, declared_len, tokio::io::empty())
                .await
                .err();
            (sync_err, async_err)
        });

        prop_assert!(outcome.is_ok());
        if let Ok((sync_err, async_err)) = outcome {
            let sync_limit_ok = matches!(
                sync_err,
                Some(ContentStoreError::Rejected(IdShapeError::ResourceLimit { .. }))
            );
            prop_assert!(sync_limit_ok);
            prop_assert_eq!(
                sync_err.as_ref().map(ContentStoreError::class),
                Some("resource_limit")
            );
            let async_limit_ok = matches!(
                async_err,
                Some(ContentStoreError::Rejected(IdShapeError::ResourceLimit { .. }))
            );
            prop_assert!(async_limit_ok);
            prop_assert_eq!(
                async_err.as_ref().map(ContentStoreError::class),
                Some("resource_limit")
            );
        }
    }

    #[test]
    fn get_detects_corrupt_bytes_and_ingest_detects_backend_mismatch(
        payload in proptest::collection::vec(any::<u8>(), 1..=1024),
        flip_idx in any::<usize>(),
    ) {
        let cid = content_id_of(&payload);
        let declared_len = u64::try_from(payload.len()).unwrap_or(u64::MAX);
        let expected_hash = Hash::from_bytes(*cid.digest());

        let mut tampered = payload.clone();
        let idx = flip_idx % tampered.len();
        if let Some(slot) = tampered.get_mut(idx) {
            *slot ^= 0x01;
        }

        let mut wrong_hash_bytes = *cid.digest();
        wrong_hash_bytes[31] ^= 0xFF;
        let wrong_hash = Hash::from_bytes(wrong_hash_bytes);

        let outcome = block_on(async {
            let corrupt_backend = MemBackend::default();
            let _ = corrupt_backend.insert_raw(expected_hash, tampered);
            let corrupt_store = ContentStore::new(corrupt_backend, ContentStoreConfig::default());
            let get_err = corrupt_store.get(&cid).await.err();

            let mismatch_backend = MemBackend {
                blobs: Mutex::new(HashMap::new()),
                override_commit_hash: Some(wrong_hash),
            };
            let mismatch_store = ContentStore::new(mismatch_backend, ContentStoreConfig::default());
            let commit_err = mismatch_store
                .ingest(&cid, declared_len, io::Cursor::new(payload.as_slice()))
                .await
                .err();

            (get_err, commit_err)
        });

        prop_assert!(outcome.is_ok());
        if let Ok((get_err, commit_err)) = outcome {
            prop_assert!(matches!(get_err, Some(ContentStoreError::Corrupt)));
            prop_assert_eq!(get_err.as_ref().map(ContentStoreError::class), Some("corrupt"));

            let backend_mismatch_ok = matches!(
                commit_err,
                Some(ContentStoreError::BackendMismatch { expected, stored })
                    if expected == expected_hash && stored == wrong_hash
            );
            prop_assert!(backend_mismatch_ok);
            prop_assert_eq!(
                commit_err.as_ref().map(ContentStoreError::class),
                Some("backend_mismatch")
            );
        }
    }
}
