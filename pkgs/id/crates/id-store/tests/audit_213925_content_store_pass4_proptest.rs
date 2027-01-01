//! Pass-4 property-based audit tests for `id_store::content_store`
//! (Refs #10244, #9120).
//!
//! Validates:
//! - Verified streaming ingest (`ingest_stream`), `contains`, `get`,
//!   idempotent re-ingest (`newly_stored == false`), and byte-exact
//!   `read_range` slicing across Bao chunk boundaries.
//! - Fail-closed ingest rejection on `Truncated`, `Overlong`,
//!   `ResourceLimit` (`max_object_bytes`), and `DigestMismatch`, leaving
//!   zero uncommitted objects in the store.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::io;

use futures_lite::StreamExt as _;
use id_store::content_id::raw_content_id;
use id_store::content_store::{ContentStore, ContentStoreConfig};
use iroh_blobs::store::fs::FsStore;
use proptest::prelude::*;
use tempfile::tempdir;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    /// `ingest_stream` must store verified bytes once (`newly_stored == true`),
    /// report `newly_stored == false` on repeat ingest, return exact bytes via
    /// `get`, and slice byte-for-byte via `read_range`.
    #[test]
    fn prop_ingest_get_contains_idempotency_and_range_slicing(
        payload in prop::collection::vec(any::<u8>(), 1..=20_480),
        raw_a in 0usize..=20_480,
        raw_b in 0usize..=20_480,
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let dir = tempdir().unwrap();
            let fs = FsStore::load(dir.path().join("blobs")).await.unwrap();
            let store = ContentStore::new(fs.blobs().clone(), ContentStoreConfig::default());

            let cid = raw_content_id(&payload);
            assert!(!store.contains(&cid).await.unwrap());
            assert!(store.get(&cid).await.unwrap().is_none());

            let first = store
                .ingest_stream(&cid, payload.len() as u64, io::Cursor::new(payload.clone()))
                .await
                .unwrap();
            assert!(first.newly_stored);
            assert_eq!(first.id, cid);
            assert_eq!(first.bytes, payload.len() as u64);

            // Second identical ingest must succeed with newly_stored == false.
            let second = store
                .ingest_stream(&cid, payload.len() as u64, io::Cursor::new(payload.clone()))
                .await
                .unwrap();
            assert!(!second.newly_stored);
            assert_eq!(second.bytes, payload.len() as u64);

            assert!(store.contains(&cid).await.unwrap());
            assert_eq!(store.get(&cid).await.unwrap().unwrap(), payload);

            let len = payload.len();
            let lo = raw_a.min(raw_b) % len;
            let hi = (raw_a.max(raw_b) % len).max(lo + 1).min(len);
            let mut stream = store
                .read_range(&cid, lo as u64, hi as u64)
                .await
                .unwrap()
                .unwrap();
            let mut sliced = Vec::new();
            while let Some(chunk) = stream.next().await {
                sliced.extend_from_slice(&chunk.unwrap());
            }
            assert_eq!(sliced.as_slice(), &payload[lo..hi]);

            fs.shutdown().await.unwrap();
        });
    }

    /// `ingest_stream` must fail closed without committing when the stream is
    /// truncated, overlong, exceeds `max_object_bytes`, or fails digest verification.
    #[test]
    fn prop_ingest_fail_closed_on_truncated_overlong_limit_and_digest_mismatch(
        payload in prop::collection::vec(any::<u8>(), 2..=1024),
        flip_idx in 0usize..=1024,
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let dir = tempdir().unwrap();
            let fs = FsStore::load(dir.path().join("blobs")).await.unwrap();
            let cid = raw_content_id(&payload);

            // 1. Resource limit exceeded before reading stream.
            let tight_cfg = ContentStoreConfig {
                max_object_bytes: (payload.len() as u64) - 1,
                ..ContentStoreConfig::default()
            };
            let tight = ContentStore::new(fs.blobs().clone(), tight_cfg);
            let err_lim = tight
                .ingest_stream(&cid, payload.len() as u64, io::Cursor::new(payload.clone()))
                .await
                .unwrap_err();
            assert_eq!(err_lim.class(), "resource_limit");
            assert!(!tight.contains(&cid).await.unwrap());

            let store = ContentStore::new(fs.blobs().clone(), ContentStoreConfig::default());

            // 2. Truncated stream (declared len > actual bytes).
            let err_trunc = store
                .ingest_stream(
                    &cid,
                    (payload.len() as u64) + 1,
                    io::Cursor::new(payload.clone()),
                )
                .await
                .unwrap_err();
            assert_eq!(err_trunc.class(), "truncated");
            assert!(!store.contains(&cid).await.unwrap());

            // 3. Overlong stream (declared len < actual bytes).
            let err_over = store
                .ingest_stream(
                    &cid,
                    (payload.len() as u64) - 1,
                    io::Cursor::new(payload.clone()),
                )
                .await
                .unwrap_err();
            assert_eq!(err_over.class(), "overlong");
            assert!(!store.contains(&cid).await.unwrap());

            // 4. Digest mismatch (1 byte flipped).
            let mut tampered = payload.clone();
            let pos = flip_idx % tampered.len();
            tampered[pos] ^= 0xFF;
            let err_dig = store
                .ingest_stream(&cid, tampered.len() as u64, io::Cursor::new(tampered))
                .await
                .unwrap_err();
            assert_eq!(err_dig.class(), "digest_mismatch");
            assert!(!store.contains(&cid).await.unwrap());

            fs.shutdown().await.unwrap();
        });
    }
}
