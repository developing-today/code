#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `id_store::tiered_blobs` covering tier-2 promotion,
//! hash-integrity refusal on corrupt remote bytes, and WriteThrough vs
//! WriteBack pending/flush state machine invariants.

use std::collections::BTreeMap;
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};

use id_store::content_store::BlobBackend;
use id_store::shared_blob_reachability::tier2_key;
use id_store::tiered_blobs::{ObjectTier, TieredBlobs, WritePolicy};
use iroh_blobs::Hash;
use proptest::prelude::*;
use tokio::runtime::Builder;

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

#[derive(Debug, Default, Clone)]
struct MemRemote {
    objects: std::sync::Arc<Mutex<BTreeMap<String, Vec<u8>>>>,
    down: std::sync::Arc<AtomicBool>,
}

impl MemRemote {
    fn check(&self) -> Result<(), anyhow::Error> {
        if self.down.load(Ordering::SeqCst) {
            anyhow::bail!("remote tier unavailable");
        }
        Ok(())
    }

    fn insert_raw(&self, key: String, bytes: Vec<u8>) {
        self.objects.lock().unwrap().insert(key, bytes);
    }

    fn contains_key(&self, key: &str) -> bool {
        self.objects.lock().unwrap().contains_key(key)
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

fn run_async<F: std::future::Future>(fut: F) -> F::Output {
    Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(fut)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn remote_hit_promotes_once_and_subsequent_reads_hit_local(
        payload in prop::collection::vec(any::<u8>(), 0..512),
        extra_reads in 1usize..5,
    ) {
        let remote = MemRemote::default();
        let hash = Hash::new(&payload);
        remote.insert_raw(tier2_key(hash.as_bytes()), payload.clone());

        let tiers = TieredBlobs::new(MemLocal::default(), remote, WritePolicy::WriteBack);
        run_async(async {
            assert!(tiers.has(hash).await.unwrap());
            assert_eq!(tiers.read(hash).await.unwrap(), Some(payload.clone()));
            for _ in 0..extra_reads {
                assert_eq!(tiers.read(hash).await.unwrap(), Some(payload.clone()));
            }
        });

        let stats = tiers.stats();
        prop_assert_eq!(stats.promoted, 1);
        prop_assert_eq!(stats.local_hits, extra_reads as u64);
        prop_assert_eq!(stats.refused_corrupt, 0);
    }

    #[test]
    fn corrupt_remote_bytes_are_always_refused_and_never_cached_locally(
        good in prop::collection::vec(any::<u8>(), 1..256),
        bad in prop::collection::vec(any::<u8>(), 0..256),
    ) {
        prop_assume!(Hash::new(&good) != Hash::new(&bad));
        let remote = MemRemote::default();
        let expected_hash = Hash::new(&good);
        remote.insert_raw(tier2_key(expected_hash.as_bytes()), bad);

        let tiers = TieredBlobs::new(MemLocal::default(), remote, WritePolicy::WriteBack);
        run_async(async {
            assert!(tiers.read(expected_hash).await.is_err());
            // A second read still refuses and increments refused_corrupt again because local stayed clean.
            assert!(tiers.read(expected_hash).await.is_err());
        });

        let stats = tiers.stats();
        prop_assert_eq!(stats.refused_corrupt, 2);
        prop_assert_eq!(stats.promoted, 0);
        prop_assert_eq!(stats.local_hits, 0);
    }

    #[test]
    fn write_back_queues_pending_survives_outage_and_flushes_cleanly(
        blobs in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..128), 1..10),
    ) {
        let remote = MemRemote::default();
        let tiers = TieredBlobs::new(MemLocal::default(), remote.clone(), WritePolicy::WriteBack);
        let mut unique_hashes = std::collections::BTreeSet::new();

        run_async(async {
            for blob in &blobs {
                let hash = tiers.commit(blob.clone()).await.unwrap();
                unique_hashes.insert(hash);
                assert_eq!(tiers.read(hash).await.unwrap(), Some(blob.clone()));
            }
        });

        prop_assert_eq!(tiers.pending().len(), unique_hashes.len());
        prop_assert_eq!(tiers.stats().uploaded, 0);

        // Flush while remote is down uploads 0 and retains all pending hashes.
        remote.down.store(true, Ordering::SeqCst);
        let uploaded_down = run_async(tiers.flush()).unwrap();
        prop_assert_eq!(uploaded_down, 0);
        prop_assert_eq!(tiers.pending().len(), unique_hashes.len());

        // Flush after recovery uploads every unique pending hash once.
        remote.down.store(false, Ordering::SeqCst);
        let uploaded_up = run_async(tiers.flush()).unwrap();
        prop_assert_eq!(uploaded_up, unique_hashes.len());
        prop_assert!(tiers.pending().is_empty());
        prop_assert_eq!(tiers.stats().uploaded, unique_hashes.len() as u64);

        for hash in &unique_hashes {
            prop_assert!(remote.contains_key(&tier2_key(hash.as_bytes())));
        }
    }

    #[test]
    fn write_through_uploads_immediately_when_up_and_queues_on_outage(
        up_blob in prop::collection::vec(any::<u8>(), 0..128),
        down_blob in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        prop_assume!(Hash::new(&up_blob) != Hash::new(&down_blob));
        let remote = MemRemote::default();
        let tiers = TieredBlobs::new(MemLocal::default(), remote.clone(), WritePolicy::WriteThrough);

        let up_hash = run_async(tiers.commit(up_blob.clone())).unwrap();
        prop_assert!(tiers.pending().is_empty());
        prop_assert_eq!(tiers.stats().uploaded, 1);
        prop_assert!(remote.contains_key(&tier2_key(up_hash.as_bytes())));

        remote.down.store(true, Ordering::SeqCst);
        let down_res = run_async(tiers.commit(down_blob.clone()));
        prop_assert!(down_res.is_err());
        let down_hash = Hash::new(&down_blob);
        prop_assert_eq!(tiers.pending(), vec![down_hash]);

        remote.down.store(false, Ordering::SeqCst);
        let flushed = run_async(tiers.flush()).unwrap();
        prop_assert_eq!(flushed, 1);
        prop_assert!(tiers.pending().is_empty());
        prop_assert_eq!(tiers.stats().uploaded, 2);
        prop_assert!(remote.contains_key(&tier2_key(down_hash.as_bytes())));
    }
}
