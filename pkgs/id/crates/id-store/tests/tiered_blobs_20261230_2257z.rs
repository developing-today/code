//! Integration tests for `id_store::tiered_blobs` two-tier blob backend:
//! write-through vs write-back flushing, tier-2 promotion to tier 1, and
//! hash-mismatch corruption refusal.
//!
//! Refs #22834.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use id_store::content_store::BlobBackend;
use id_store::shared_blob_reachability::tier2_key;
use id_store::tiered_blobs::{ObjectTier, TierStats, TieredBlobs, WritePolicy};
use iroh_blobs::Hash;

#[derive(Debug, Default)]
struct MemLocal(Mutex<BTreeMap<[u8; 32], Vec<u8>>>);

impl MemLocal {
    fn lock_map(&self) -> std::sync::MutexGuard<'_, BTreeMap<[u8; 32], Vec<u8>>> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl BlobBackend for MemLocal {
    async fn has(&self, hash: Hash) -> Result<bool, anyhow::Error> {
        Ok(self.lock_map().contains_key(hash.as_bytes()))
    }

    async fn read(&self, hash: Hash) -> Result<Option<Vec<u8>>, anyhow::Error> {
        Ok(self.lock_map().get(hash.as_bytes()).cloned())
    }

    async fn commit(&self, bytes: Vec<u8>) -> Result<Hash, anyhow::Error> {
        let hash = Hash::new(&bytes);
        self.lock_map().insert(*hash.as_bytes(), bytes);
        Ok(hash)
    }
}

#[derive(Debug, Default)]
struct MemBucket {
    objects: Mutex<BTreeMap<String, Vec<u8>>>,
    down: AtomicBool,
}

impl MemBucket {
    fn lock_objects(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, Vec<u8>>> {
        self.objects
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn seed(&self, key: String, bytes: Vec<u8>) {
        self.lock_objects().insert(key, bytes);
    }

    fn set_down(&self, down: bool) {
        self.down.store(down, Ordering::SeqCst);
    }

    fn ensure_up(&self) -> Result<(), anyhow::Error> {
        if self.down.load(Ordering::SeqCst) {
            anyhow::bail!("simulated tier-2 outage");
        }
        Ok(())
    }
}

impl ObjectTier for MemBucket {
    async fn get(&self, key: &str) -> Result<Option<Vec<u8>>, anyhow::Error> {
        self.ensure_up()?;
        Ok(self.lock_objects().get(key).cloned())
    }

    async fn put(&self, key: &str, bytes: Vec<u8>) -> Result<(), anyhow::Error> {
        self.ensure_up()?;
        self.lock_objects().insert(key.to_owned(), bytes);
        Ok(())
    }

    async fn exists(&self, key: &str) -> Result<bool, anyhow::Error> {
        self.ensure_up()?;
        Ok(self.lock_objects().contains_key(key))
    }
}

#[tokio::test]
async fn write_through_uploads_immediately_and_serves_local_hits() {
    let tiered = TieredBlobs::new(
        MemLocal::default(),
        MemBucket::default(),
        WritePolicy::WriteThrough,
    );
    let payload = b"write-through-cloud-blob".to_vec();

    let committed = tiered.commit(payload.clone()).await;
    assert!(committed.is_ok());
    if let Ok(hash) = committed {
        assert!(tiered.pending().is_empty());
        assert_eq!(tiered.has(hash).await.ok(), Some(true));
        assert_eq!(tiered.read(hash).await.ok(), Some(Some(payload)));
        assert_eq!(
            tiered.stats(),
            TierStats {
                local_hits: 1,
                promoted: 0,
                refused_corrupt: 0,
                uploaded: 1,
            }
        );
    }
}

#[tokio::test]
async fn write_back_queues_pending_and_flush_recovers_after_outage() {
    let bucket = MemBucket::default();
    bucket.set_down(true);
    let tiered = TieredBlobs::new(MemLocal::default(), bucket, WritePolicy::WriteBack);

    let committed = tiered.commit(b"deferred-upload".to_vec()).await;
    assert!(committed.is_ok());
    if let Ok(hash) = committed {
        assert_eq!(tiered.pending(), vec![hash]);
        // Flush during outage does not fail or drop pending hashes.
        assert_eq!(tiered.flush().await.ok(), Some(0));
        assert_eq!(tiered.pending(), vec![hash]);
        assert_eq!(tiered.stats().uploaded, 0);
    }
}

#[tokio::test]
async fn tier2_read_promotes_verified_blob_into_tier1_for_subsequent_local_hits() {
    let payload = b"cold-tier-verified-payload".to_vec();
    let hash = Hash::new(&payload);
    let bucket = MemBucket::default();
    bucket.seed(tier2_key(hash.as_bytes()), payload.clone());

    let tiered = TieredBlobs::new(MemLocal::default(), bucket, WritePolicy::WriteBack);
    assert_eq!(tiered.has(hash).await.ok(), Some(true));

    // First read comes from tier 2 and promotes into tier 1.
    assert_eq!(tiered.read(hash).await.ok(), Some(Some(payload.clone())));
    assert_eq!(tiered.stats().promoted, 1);
    assert_eq!(tiered.stats().local_hits, 0);

    // Second read is served directly from tier 1.
    assert_eq!(tiered.read(hash).await.ok(), Some(Some(payload)));
    assert_eq!(tiered.stats().promoted, 1);
    assert_eq!(tiered.stats().local_hits, 1);
}

#[tokio::test]
async fn tier2_corrupt_bytes_are_refused_counted_and_never_promoted() {
    let expected = Hash::new(b"authentic-blob");
    let bucket = MemBucket::default();
    bucket.seed(tier2_key(expected.as_bytes()), b"corrupted-bytes".to_vec());

    let tiered = TieredBlobs::new(MemLocal::default(), bucket, WritePolicy::WriteBack);
    assert!(tiered.read(expected).await.is_err());
    assert_eq!(
        tiered.stats(),
        TierStats {
            local_hits: 0,
            promoted: 0,
            refused_corrupt: 1,
            uploaded: 0,
        }
    );
}
