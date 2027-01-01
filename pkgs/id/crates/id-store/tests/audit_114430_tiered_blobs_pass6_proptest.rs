//! Pass 6 property-based tests for `id_store::tiered_blobs` (Refs #22834, Refs #4405).
//!
//! Validates `WriteThrough` vs `WriteBack` commit semantics, tier-2 hash
//! verification and promotion into tier 1, corrupt-object refusal, and retry
//! of failed uploads via `flush`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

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
            anyhow::bail!("remote tier offline");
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
    fn write_through_and_write_back_preserve_content_and_pending_invariants(
        payloads in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..256), 1..8),
        write_through in any::<bool>(),
    ) {
        block_on(async move {
            let policy = if write_through {
                WritePolicy::WriteThrough
            } else {
                WritePolicy::WriteBack
            };
            let tiers = TieredBlobs::new(MemLocal::default(), MemRemote::default(), policy);

            let mut expected = BTreeMap::new();
            for payload in payloads {
                let hash = tiers.commit(payload.clone()).await.unwrap();
                prop_assert_eq!(hash, Hash::new(&payload));
                expected.insert(*hash.as_bytes(), payload);
            }

            if write_through {
                prop_assert!(tiers.pending().is_empty());
                prop_assert_eq!(tiers.stats().uploaded, expected.len() as u64);
            } else {
                prop_assert_eq!(tiers.pending().len(), expected.len());
                prop_assert_eq!(tiers.stats().uploaded, 0);
                let flushed = tiers.flush().await.unwrap();
                prop_assert_eq!(flushed, expected.len());
                prop_assert!(tiers.pending().is_empty());
            }

            for (raw_hash, body) in &expected {
                let hash = Hash::from_bytes(*raw_hash);
                prop_assert!(tiers.has(hash).await.unwrap());
                prop_assert_eq!(tiers.read(hash).await.unwrap(), Some(body.clone()));
            }
            prop_assert_eq!(tiers.stats().local_hits, expected.len() as u64);
            Ok(())
        })?;
    }

    #[test]
    fn remote_promotion_verifies_hash_and_refuses_corrupt_bytes(
        real in prop::collection::vec(any::<u8>(), 0..256),
        corrupt_tail in prop::collection::vec(any::<u8>(), 1..16),
    ) {
        block_on(async move {
            let real_hash = Hash::new(&real);
            let tiers = TieredBlobs::new(
                MemLocal::default(),
                MemRemote::default(),
                WritePolicy::WriteBack,
            );
            tiers
                .remote
                .objects
                .lock()
                .unwrap()
                .insert(tier2_key(real_hash.as_bytes()), real.clone());

            prop_assert!(tiers.has(real_hash).await.unwrap());
            prop_assert_eq!(tiers.read(real_hash).await.unwrap(), Some(real.clone()));
            prop_assert_eq!(tiers.stats().promoted, 1);
            // Second read is served locally.
            prop_assert_eq!(tiers.read(real_hash).await.unwrap(), Some(real.clone()));
            prop_assert_eq!(tiers.stats().local_hits, 1);

            // Corrupt remote entry for a fresh hash must be refused and never promoted.
            let mut bad_bytes = real;
            bad_bytes.extend_from_slice(&corrupt_tail);
            let target = Hash::new(b"expected-distinct-content");
            if Hash::new(&bad_bytes) != target {
                let bad_tiers = TieredBlobs::new(
                    MemLocal::default(),
                    MemRemote::default(),
                    WritePolicy::WriteBack,
                );
                bad_tiers
                    .remote
                    .objects
                    .lock()
                    .unwrap()
                    .insert(tier2_key(target.as_bytes()), bad_bytes);
                prop_assert!(bad_tiers.read(target).await.is_err());
                prop_assert_eq!(bad_tiers.stats().refused_corrupt, 1);
                prop_assert!(!bad_tiers.local.has(target).await.unwrap());
            }
            Ok(())
        })?;
    }

    #[test]
    fn failed_remote_uploads_remain_pending_until_recovery(
        payload in prop::collection::vec(any::<u8>(), 1..128),
    ) {
        block_on(async move {
            let tiers = TieredBlobs::new(
                MemLocal::default(),
                MemRemote::default(),
                WritePolicy::WriteThrough,
            );
            tiers.remote.down.store(true, Ordering::SeqCst);
            let expected_hash = Hash::new(&payload);
            prop_assert!(tiers.commit(payload.clone()).await.is_err());
            prop_assert_eq!(tiers.pending(), vec![expected_hash]);
            prop_assert!(tiers.local.has(expected_hash).await.unwrap());
            prop_assert_eq!(tiers.flush().await.unwrap(), 0);
            prop_assert_eq!(tiers.pending(), vec![expected_hash]);

            tiers.remote.down.store(false, Ordering::SeqCst);
            prop_assert_eq!(tiers.flush().await.unwrap(), 1);
            prop_assert!(tiers.pending().is_empty());
            prop_assert!(
                tiers
                    .remote
                    .exists(&tier2_key(expected_hash.as_bytes()))
                    .await
                    .unwrap()
            );
            Ok(())
        })?;
    }
}
