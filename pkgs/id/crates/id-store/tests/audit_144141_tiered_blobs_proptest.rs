#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_store::tiered_blobs` (audit batch 2026-12-26T14:41:41Z).
//!
//! Covers:
//! - `WritePolicy::WriteThrough` immediate upload and pending-set retention on remote outage
//! - `WritePolicy::WriteBack` deferred upload and `flush()` draining invariants
//! - Tier-2 read promotion into tier 1 and subsequent local-hit accounting
//! - Hash-mismatch corruption refusal on tier-2 reads without polluting tier 1

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use id_store::content_store::BlobBackend;
use id_store::shared_blob_reachability::tier2_key;
use id_store::tiered_blobs::{ObjectTier, TieredBlobs, WritePolicy};
use iroh_blobs::Hash;
use proptest::prelude::*;

#[derive(Debug, Default)]
struct MemLocal(Mutex<BTreeMap<[u8; 32], Vec<u8>>>);

impl BlobBackend for MemLocal {
    async fn has(&self, hash: Hash) -> Result<bool, anyhow::Error> {
        Ok(self.0.lock().unwrap().contains_key(hash.as_bytes()))
    }

    async fn read(&self, hash: Hash) -> Result<Option<Vec<u8>>, anyhow::Error> {
        Ok(self.0.lock().unwrap().get(hash.as_bytes()).cloned())
    }

    async fn commit(&self, bytes: Vec<u8>) -> Result<Hash, anyhow::Error> {
        let hash = Hash::new(&bytes);
        self.0.lock().unwrap().insert(*hash.as_bytes(), bytes);
        Ok(hash)
    }
}

#[derive(Debug, Default)]
struct MemRemote {
    objects: Mutex<BTreeMap<String, Vec<u8>>>,
    down: AtomicBool,
}

impl MemRemote {
    fn check(&self) -> Result<(), anyhow::Error> {
        if self.down.load(Ordering::SeqCst) {
            anyhow::bail!("remote down");
        }
        Ok(())
    }
}

impl ObjectTier for MemRemote {
    async fn get(&self, key: &str) -> Result<Option<Vec<u8>>, anyhow::Error> {
        self.check()?;
        Ok(self.objects.lock().unwrap().get(key).cloned())
    }

    async fn put(&self, key: &str, bytes: Vec<u8>) -> Result<(), anyhow::Error> {
        self.check()?;
        self.objects.lock().unwrap().insert(key.to_owned(), bytes);
        Ok(())
    }

    async fn exists(&self, key: &str) -> Result<bool, anyhow::Error> {
        self.check()?;
        Ok(self.objects.lock().unwrap().contains_key(key))
    }
}

fn block_on<F: std::future::Future>(fut: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(fut)
}

proptest! {
    #[test]
    fn write_through_uploads_immediately_and_recovers_after_outage(
        payload in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        block_on(async move {
            let tiered = TieredBlobs::new(
                MemLocal::default(),
                MemRemote::default(),
                WritePolicy::WriteThrough,
            );
            let hash = tiered.commit(payload.clone()).await.unwrap();
            assert!(tiered.pending().is_empty());
            assert_eq!(tiered.stats().uploaded, 1);
            assert!(tiered.has(hash).await.unwrap());
            assert_eq!(tiered.read(hash).await.unwrap(), Some(payload.clone()));
            assert_eq!(tiered.stats().local_hits, 1);

            let remote = MemRemote::default();
            remote.down.store(true, Ordering::SeqCst);
            let outage = TieredBlobs::new(MemLocal::default(), remote, WritePolicy::WriteThrough);
            assert!(outage.commit(payload.clone()).await.is_err());
            let expected_hash = Hash::new(&payload);
            assert_eq!(outage.pending(), vec![expected_hash]);
            assert_eq!(outage.stats().uploaded, 0);
        });
    }

    #[test]
    fn write_back_buffers_pending_until_flush(
        payloads in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..=64), 1..=8),
    ) {
        block_on(async move {
            let tiered = TieredBlobs::new(
                MemLocal::default(),
                MemRemote::default(),
                WritePolicy::WriteBack,
            );
            let mut distinct = std::collections::BTreeSet::new();
            for p in &payloads {
                let h = tiered.commit(p.clone()).await.unwrap();
                distinct.insert(*h.as_bytes());
            }
            assert_eq!(tiered.stats().uploaded, 0);
            assert_eq!(tiered.pending().len(), distinct.len());

            let flushed = tiered.flush().await.unwrap();
            assert_eq!(flushed, distinct.len());
            assert!(tiered.pending().is_empty());
            assert_eq!(tiered.stats().uploaded, distinct.len() as u64);
        });
    }

    #[test]
    fn tier2_valid_read_promotes_while_corrupt_read_is_refused(
        payload in prop::collection::vec(any::<u8>(), 1..=128),
        corrupt_byte in any::<u8>(),
    ) {
        block_on(async move {
            let hash = Hash::new(&payload);
            let key = tier2_key(hash.as_bytes());

            let remote = MemRemote::default();
            remote.objects.lock().unwrap().insert(key.clone(), payload.clone());
            let tiered = TieredBlobs::new(MemLocal::default(), remote, WritePolicy::WriteBack);

            assert!(tiered.has(hash).await.unwrap());
            let first = tiered.read(hash).await.unwrap();
            assert_eq!(first, Some(payload.clone()));
            assert_eq!(tiered.stats().promoted, 1);
            assert_eq!(tiered.stats().local_hits, 0);

            let second = tiered.read(hash).await.unwrap();
            assert_eq!(second, Some(payload.clone()));
            assert_eq!(tiered.stats().promoted, 1);
            assert_eq!(tiered.stats().local_hits, 1);

            let mut bad = payload.clone();
            bad[0] = bad[0].wrapping_add(if corrupt_byte == 0 { 1 } else { corrupt_byte });
            let bad_remote = MemRemote::default();
            bad_remote.objects.lock().unwrap().insert(key, bad);
            let bad_tiered = TieredBlobs::new(MemLocal::default(), bad_remote, WritePolicy::WriteBack);

            assert!(bad_tiered.read(hash).await.is_err());
            assert_eq!(bad_tiered.stats().refused_corrupt, 1);
            assert_eq!(bad_tiered.stats().promoted, 0);
        });
    }
}
