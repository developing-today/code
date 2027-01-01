//! Contract tests for `id_store::tiered_blobs::TieredBlobs` covering
//! `WritePolicy::WriteThrough` vs `WritePolicy::WriteBack`, hash-verified
//! tier-2 promotion, corrupt object refusal, `TierStats` observability, and
//! resilient `flush()` retry semantics.
//!
//! Refs #22834.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::Result;
use id_store::content_store::BlobBackend;
use id_store::shared_blob_reachability::tier2_key;
use id_store::tiered_blobs::{ObjectTier, TierStats, TieredBlobs, WritePolicy};
use iroh_blobs::Hash;

#[derive(Debug, Default, Clone)]
struct MemLocal(Arc<Mutex<BTreeMap<[u8; 32], Vec<u8>>>>);

impl MemLocal {
    fn lock_map(&self) -> std::sync::MutexGuard<'_, BTreeMap<[u8; 32], Vec<u8>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl BlobBackend for MemLocal {
    async fn has(&self, hash: Hash) -> Result<bool> {
        Ok(self.lock_map().contains_key(hash.as_bytes()))
    }

    async fn read(&self, hash: Hash) -> Result<Option<Vec<u8>>> {
        Ok(self.lock_map().get(hash.as_bytes()).cloned())
    }

    async fn commit(&self, bytes: Vec<u8>) -> Result<Hash> {
        let hash = Hash::new(&bytes);
        self.lock_map().insert(*hash.as_bytes(), bytes);
        Ok(hash)
    }
}

#[derive(Debug, Default, Clone)]
struct MemRemote {
    objects: Arc<Mutex<BTreeMap<String, Vec<u8>>>>,
    offline: Arc<AtomicBool>,
}

impl MemRemote {
    fn lock_map(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, Vec<u8>>> {
        self.objects.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn check_online(&self) -> Result<()> {
        if self.offline.load(Ordering::SeqCst) {
            anyhow::bail!("remote object tier offline");
        }
        Ok(())
    }
}

impl ObjectTier for MemRemote {
    async fn get(&self, key: &str) -> Result<Option<Vec<u8>>> {
        self.check_online()?;
        Ok(self.lock_map().get(key).cloned())
    }

    async fn put(&self, key: &str, bytes: Vec<u8>) -> Result<()> {
        self.check_online()?;
        self.lock_map().insert(key.to_owned(), bytes);
        Ok(())
    }

    async fn exists(&self, key: &str) -> Result<bool> {
        self.check_online()?;
        Ok(self.lock_map().contains_key(key))
    }
}

#[tokio::test]
async fn write_through_uploads_synchronously_and_tracks_local_hits() -> Result<()> {
    let local = MemLocal::default();
    let remote = MemRemote::default();
    let store = TieredBlobs::new(local.clone(), remote.clone(), WritePolicy::WriteThrough);

    let hash = store.commit(b"cloud-blob-2254z".to_vec()).await?;
    assert!(local.has(hash).await?);
    assert!(remote.exists(&tier2_key(hash.as_bytes())).await?);
    assert!(store.pending().is_empty());

    assert_eq!(store.read(hash).await?, Some(b"cloud-blob-2254z".to_vec()));
    assert_eq!(
        store.stats(),
        TierStats {
            local_hits: 1,
            promoted: 0,
            refused_corrupt: 0,
            uploaded: 1,
        }
    );
    Ok(())
}

#[tokio::test]
async fn tier_two_reads_promote_verified_bytes_and_refuse_corrupt_objects() -> Result<()> {
    let local = MemLocal::default();
    let remote = MemRemote::default();
    let store = TieredBlobs::new(local.clone(), remote.clone(), WritePolicy::WriteBack);

    let good_hash = Hash::new(b"verified-cold-payload");
    remote.lock_map().insert(
        tier2_key(good_hash.as_bytes()),
        b"verified-cold-payload".to_vec(),
    );

    // First read fetches from tier 2 and promotes to tier 1; second read hits tier 1.
    assert!(store.has(good_hash).await?);
    assert_eq!(
        store.read(good_hash).await?,
        Some(b"verified-cold-payload".to_vec())
    );
    assert!(local.has(good_hash).await?);
    assert_eq!(
        store.read(good_hash).await?,
        Some(b"verified-cold-payload".to_vec())
    );

    // Corrupt tier-2 payload is rejected, increments refused_corrupt, and never enters tier 1.
    let bad_hash = Hash::new(b"expected-bytes");
    remote
        .lock_map()
        .insert(tier2_key(bad_hash.as_bytes()), b"tampered-bytes".to_vec());
    assert!(store.read(bad_hash).await.is_err());
    assert!(!local.has(bad_hash).await?);

    // Missing hash returns Ok(None).
    assert_eq!(store.read(Hash::new(b"missing")).await?, None);

    assert_eq!(
        store.stats(),
        TierStats {
            local_hits: 1,
            promoted: 1,
            refused_corrupt: 1,
            uploaded: 0,
        }
    );
    Ok(())
}

#[tokio::test]
async fn write_back_queues_pending_and_flush_retries_after_outage() -> Result<()> {
    let local = MemLocal::default();
    let remote = MemRemote::default();
    let store = TieredBlobs::new(local, remote.clone(), WritePolicy::WriteBack);

    let h1 = store.commit(b"chunk-one".to_vec()).await?;
    let h2 = store.commit(b"chunk-two".to_vec()).await?;
    assert_eq!(store.pending().len(), 2);

    remote.offline.store(true, Ordering::SeqCst);
    assert_eq!(store.flush().await?, 0);
    assert_eq!(store.pending().len(), 2);

    remote.offline.store(false, Ordering::SeqCst);
    assert_eq!(store.flush().await?, 2);
    assert!(store.pending().is_empty());
    assert!(remote.exists(&tier2_key(h1.as_bytes())).await?);
    assert!(remote.exists(&tier2_key(h2.as_bytes())).await?);
    assert_eq!(store.stats().uploaded, 2);
    Ok(())
}
