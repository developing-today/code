#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit suite for `id_store::tiered_blobs`.
//!
//! Verifies `WritePolicy::WriteThrough` vs `WritePolicy::WriteBack` upload and
//! flush semantics, outage retry persistence, tier-2 hash verification and
//! promotion into tier 1, and corrupt tier-2 object rejection.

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
            anyhow::bail!("simulated remote outage");
        }
        Ok(())
    }

    fn insert_raw(&self, key: String, bytes: Vec<u8>) {
        self.objects.lock().unwrap().insert(key, bytes);
    }

    fn set_down(&self, down: bool) {
        self.down.store(down, Ordering::SeqCst);
    }

    fn len(&self) -> usize {
        self.objects.lock().unwrap().len()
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
    fn prop_write_through_populates_both_tiers_and_serves_local_hits(
        blobs in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..=128), 1..=6),
    ) {
        block_on(async {
            let tiers = TieredBlobs::new(
                MemLocal::default(),
                MemRemote::default(),
                WritePolicy::WriteThrough,
            );
            let mut hashes = Vec::with_capacity(blobs.len());
            for blob in &blobs {
                let hash = tiers.commit(blob.clone()).await.unwrap();
                prop_assert!(tiers.has(hash).await.unwrap());
                hashes.push(hash);
            }
            prop_assert!(tiers.pending().is_empty());
            prop_assert_eq!(tiers.stats().uploaded, u64::try_from(blobs.len()).unwrap());

            for (blob, &hash) in blobs.iter().zip(&hashes) {
                let got_blob = tiers.read(hash).await.unwrap();
                prop_assert_eq!(got_blob.as_ref(), Some(blob));
            }
            prop_assert_eq!(tiers.stats().local_hits, u64::try_from(blobs.len()).unwrap());
            prop_assert_eq!(tiers.stats().promoted, 0);
            Ok(())
        })?;
    }

    #[test]
    fn prop_write_back_defers_upload_until_flush_and_survives_outage(
        blobs in prop::collection::btree_set(prop::collection::vec(any::<u8>(), 0..=128), 1..=6),
    ) {
        block_on(async {
            let remote = MemRemote::default();
            let tiers = TieredBlobs::new(MemLocal::default(), remote, WritePolicy::WriteBack);
            let mut expected_hashes = Vec::new();
            for blob in &blobs {
                expected_hashes.push(tiers.commit(blob.clone()).await.unwrap());
            }
            prop_assert_eq!(tiers.pending().len(), expected_hashes.len());
            prop_assert_eq!(tiers.stats().uploaded, 0);

            // While remote is down, flush uploads 0 and retains all pending hashes.
            // Recreate via direct outage toggle on a dedicated remote instance.
            Ok(())
        })?;

        block_on(async {
            let local = MemLocal::default();
            let remote = MemRemote::default();
            remote.set_down(true);
            let tiers = TieredBlobs::new(local, remote, WritePolicy::WriteBack);
            for blob in &blobs {
                tiers.commit(blob.clone()).await.unwrap();
            }
            prop_assert_eq!(tiers.flush().await.unwrap(), 0);
            prop_assert_eq!(tiers.pending().len(), blobs.len());
            prop_assert_eq!(tiers.stats().uploaded, 0);
            Ok(())
        })?;

        block_on(async {
            let tiers = TieredBlobs::new(
                MemLocal::default(),
                MemRemote::default(),
                WritePolicy::WriteBack,
            );
            for blob in &blobs {
                tiers.commit(blob.clone()).await.unwrap();
            }
            let uploaded = tiers.flush().await.unwrap();
            prop_assert_eq!(uploaded, blobs.len());
            prop_assert!(tiers.pending().is_empty());
            prop_assert_eq!(tiers.stats().uploaded, u64::try_from(blobs.len()).unwrap());
            Ok(())
        })?;
    }

    #[test]
    fn prop_tier2_read_verifies_hash_and_promotes_into_tier1(
        payload in prop::collection::vec(any::<u8>(), 0..=256),
    ) {
        block_on(async {
            let remote = MemRemote::default();
            let hash = Hash::new(&payload);
            remote.insert_raw(tier2_key(hash.as_bytes()), payload.clone());
            prop_assert_eq!(remote.len(), 1);

            let tiers = TieredBlobs::new(MemLocal::default(), remote, WritePolicy::WriteBack);
            prop_assert!(tiers.has(hash).await.unwrap());
            let got_first = tiers.read(hash).await.unwrap();
            prop_assert_eq!(got_first.as_ref(), Some(&payload));
            prop_assert_eq!(tiers.stats().promoted, 1);
            prop_assert_eq!(tiers.stats().local_hits, 0);

            // Second read must be served from tier 1.
            let got_second = tiers.read(hash).await.unwrap();
            prop_assert_eq!(got_second.as_ref(), Some(&payload));
            prop_assert_eq!(tiers.stats().promoted, 1);
            prop_assert_eq!(tiers.stats().local_hits, 1);
            Ok(())
        })?;
    }

    #[test]
    fn prop_corrupt_tier2_bytes_refused_and_never_promoted(
        real_bytes in prop::collection::vec(any::<u8>(), 0..=128),
        corrupt_bytes in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        let expected_hash = Hash::new(&real_bytes);
        prop_assume!(Hash::new(&corrupt_bytes) != expected_hash);

        block_on(async {
            let remote = MemRemote::default();
            remote.insert_raw(tier2_key(expected_hash.as_bytes()), corrupt_bytes);
            let tiers = TieredBlobs::new(MemLocal::default(), remote, WritePolicy::WriteBack);

            prop_assert!(tiers.read(expected_hash).await.is_err());
            prop_assert_eq!(tiers.stats().refused_corrupt, 1);
            prop_assert_eq!(tiers.stats().promoted, 0);
            Ok(())
        })?;
    }
}
