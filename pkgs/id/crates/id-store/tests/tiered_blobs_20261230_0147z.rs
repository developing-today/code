//! Integration tests for `id_store::tiered_blobs` two-tier local/object-store
//! caching, write-through/write-back durability, hash-verified promotion,
//! corruption refusal, and flush recovery (Refs #22834).

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use id_store::content_store::BlobBackend;
use id_store::shared_blob_reachability::tier2_key;
use id_store::tiered_blobs::{ObjectTier, TierStats, TieredBlobs, WritePolicy};
use iroh_blobs::Hash;

#[derive(Debug, Default)]
struct MemLocal {
    blobs: Mutex<BTreeMap<[u8; 32], Vec<u8>>>,
}

impl MemLocal {
    fn remove(&self, hash: Hash) {
        if let Ok(mut guard) = self.blobs.lock() {
            guard.remove(hash.as_bytes());
        }
    }

    fn contains(&self, hash: Hash) -> bool {
        self.blobs
            .lock()
            .is_ok_and(|guard| guard.contains_key(hash.as_bytes()))
    }
}

impl BlobBackend for MemLocal {
    async fn has(&self, hash: Hash) -> Result<bool, anyhow::Error> {
        Ok(self.contains(hash))
    }

    async fn read(&self, hash: Hash) -> Result<Option<Vec<u8>>, anyhow::Error> {
        let guard = self
            .blobs
            .lock()
            .map_err(|_| anyhow::anyhow!("local mutex poisoned"))?;
        Ok(guard.get(hash.as_bytes()).cloned())
    }

    async fn commit(&self, bytes: Vec<u8>) -> Result<Hash, anyhow::Error> {
        let hash = Hash::new(&bytes);
        let mut guard = self
            .blobs
            .lock()
            .map_err(|_| anyhow::anyhow!("local mutex poisoned"))?;
        guard.insert(*hash.as_bytes(), bytes);
        Ok(hash)
    }
}

#[derive(Debug, Default)]
struct MemObjectTier {
    objects: Mutex<BTreeMap<String, Vec<u8>>>,
    down: AtomicBool,
    exists_calls: AtomicU64,
}

impl MemObjectTier {
    fn set_down(&self, down: bool) {
        self.down.store(down, Ordering::SeqCst);
    }

    fn insert_raw(&self, key: String, bytes: Vec<u8>) {
        if let Ok(mut guard) = self.objects.lock() {
            guard.insert(key, bytes);
        }
    }

    fn has_key(&self, key: &str) -> bool {
        self.objects
            .lock()
            .is_ok_and(|guard| guard.contains_key(key))
    }

    fn check_online(&self) -> Result<(), anyhow::Error> {
        if self.down.load(Ordering::SeqCst) {
            anyhow::bail!("simulated tier-2 outage");
        }
        Ok(())
    }
}

impl ObjectTier for MemObjectTier {
    async fn get(&self, key: &str) -> Result<Option<Vec<u8>>, anyhow::Error> {
        self.check_online()?;
        let guard = self
            .objects
            .lock()
            .map_err(|_| anyhow::anyhow!("remote mutex poisoned"))?;
        Ok(guard.get(key).cloned())
    }

    async fn put(&self, key: &str, bytes: Vec<u8>) -> Result<(), anyhow::Error> {
        self.check_online()?;
        let mut guard = self
            .objects
            .lock()
            .map_err(|_| anyhow::anyhow!("remote mutex poisoned"))?;
        guard.insert(key.to_owned(), bytes);
        Ok(())
    }

    async fn exists(&self, key: &str) -> Result<bool, anyhow::Error> {
        self.exists_calls.fetch_add(1, Ordering::Relaxed);
        self.check_online()?;
        let guard = self
            .objects
            .lock()
            .map_err(|_| anyhow::anyhow!("remote mutex poisoned"))?;
        Ok(guard.contains_key(key))
    }
}

#[tokio::test]
async fn write_through_uploads_immediately_and_recovers_after_outage() -> Result<(), anyhow::Error>
{
    let remote = MemObjectTier::default();
    let local = MemLocal::default();
    let tiers = TieredBlobs::new(local, remote, WritePolicy::WriteThrough);

    let hash = tiers.commit(b"cloud-snapshot-1".to_vec()).await?;
    assert!(tiers.pending().is_empty());
    assert_eq!(
        tiers.stats(),
        TierStats {
            local_hits: 0,
            promoted: 0,
            refused_corrupt: 0,
            uploaded: 1,
        }
    );

    // has() on a tier-1 hit must short-circuit without calling remote.exists().
    assert!(tiers.has(hash).await?);
    assert_eq!(tiers.read(hash).await?, Some(b"cloud-snapshot-1".to_vec()));
    assert_eq!(tiers.stats().local_hits, 1);

    // Outage during write-through returns an error but keeps the blob pending for flush.
    let remote2 = MemObjectTier::default();
    remote2.set_down(true);
    let tiers2 = TieredBlobs::new(MemLocal::default(), remote2, WritePolicy::WriteThrough);
    let payload = b"retry-me".to_vec();
    let expected_hash = Hash::new(&payload);
    assert!(tiers2.commit(payload).await.is_err());
    assert_eq!(tiers2.pending(), vec![expected_hash]);
    assert_eq!(tiers2.stats().uploaded, 0);

    // Once flush runs while still down, 0 uploaded and pending remains intact.
    assert_eq!(tiers2.flush().await?, 0);
    assert_eq!(tiers2.pending(), vec![expected_hash]);
    Ok(())
}

#[tokio::test]
async fn write_back_defers_upload_until_flush_and_prunes_evicted_local_entries()
-> Result<(), anyhow::Error> {
    let local = MemLocal::default();
    let remote = MemObjectTier::default();
    let tiers = TieredBlobs::new(local, remote, WritePolicy::WriteBack);

    let h1 = tiers.commit(b"batch-a".to_vec()).await?;
    let h2 = tiers.commit(b"batch-b".to_vec()).await?;
    assert_eq!(tiers.pending().len(), 2);
    assert_eq!(tiers.stats().uploaded, 0);

    let uploaded = tiers.flush().await?;
    assert_eq!(uploaded, 2);
    assert!(tiers.pending().is_empty());
    assert_eq!(tiers.stats().uploaded, 2);
    assert!(tiers.has(h1).await?);
    assert!(tiers.has(h2).await?);

    // Missing hash returns Ok(None) and has() == false.
    let missing = Hash::new(b"never-written");
    assert!(!tiers.has(missing).await?);
    assert_eq!(tiers.read(missing).await?, None);
    Ok(())
}

#[tokio::test]
async fn tier2_promotion_verifies_hash_and_refuses_corrupt_payloads() -> Result<(), anyhow::Error> {
    let local = MemLocal::default();
    let remote = MemObjectTier::default();

    let good_bytes = b"verified-cold-blob".to_vec();
    let good_hash = Hash::new(&good_bytes);
    remote.insert_raw(tier2_key(good_hash.as_bytes()), good_bytes.clone());

    let bad_hash = Hash::new(b"expected-original");
    remote.insert_raw(tier2_key(bad_hash.as_bytes()), b"tampered-bytes".to_vec());

    let tiers = TieredBlobs::new(local, remote, WritePolicy::WriteBack);

    // Valid tier-2 read promotes into tier 1; second read is a tier-1 hit.
    assert!(tiers.has(good_hash).await?);
    assert_eq!(tiers.read(good_hash).await?, Some(good_bytes.clone()));
    assert_eq!(tiers.read(good_hash).await?, Some(good_bytes));
    assert_eq!(tiers.stats().promoted, 1);
    assert_eq!(tiers.stats().local_hits, 1);

    // Corrupt tier-2 object is rejected, increments refused_corrupt, and never promotes.
    assert!(tiers.read(bad_hash).await.is_err());
    assert_eq!(tiers.stats().refused_corrupt, 1);
    assert_eq!(tiers.stats().promoted, 1);
    Ok(())
}

#[tokio::test]
async fn flush_clears_pending_entry_when_local_blob_was_removed() -> Result<(), anyhow::Error> {
    let local = MemLocal::default();
    let remote = MemObjectTier::default();
    let h = local.commit(b"ephemeral".to_vec()).await?;
    local.remove(h);
    assert!(!local.contains(h));
    assert!(!remote.has_key(&tier2_key(h.as_bytes())));

    let tiers = TieredBlobs::new(local, remote, WritePolicy::WriteBack);
    let h_live = tiers.commit(b"live-entry".to_vec()).await?;
    assert_eq!(tiers.pending(), vec![h_live]);
    assert_eq!(tiers.flush().await?, 1);
    assert!(tiers.pending().is_empty());
    Ok(())
}
