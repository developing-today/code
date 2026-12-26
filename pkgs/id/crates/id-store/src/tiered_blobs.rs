//! A two-tier blob backend: local disk first, an S3-compatible object
//! store behind it (IDEA-0494, #22834).
//!
//! [`TieredBlobs`] is a [`BlobBackend`], so a [`ContentStore`] runs over
//! it unchanged. Tier 1 is any local backend (the Iroh store in a node).
//! Tier 2 is anything that implements [`ObjectTier`], the three calls an
//! S3-compatible bucket offers: get, put and exists by key.
//!
//! - Keys are the content hash alone ([`tier2_key`]), so one blob has one
//!   object whichever namespace wrote it.
//! - A tier-2 read is checked against its hash before it is used. A
//!   mismatch is an error and the bytes are never served or kept.
//! - A verified tier-2 read is promoted into tier 1, so the next read is
//!   local.
//! - Writes land in tier 1 first. Under [`WritePolicy::WriteThrough`] the
//!   upload happens in the same call and its failure is returned; under
//!   [`WritePolicy::WriteBack`] it waits for [`TieredBlobs::flush`]. A
//!   failed upload stays pending either way.
//!
//! [`ContentStore`]: crate::content_store::ContentStore

use std::collections::BTreeSet;
use std::future::Future;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use iroh_blobs::Hash;

use crate::content_store::BlobBackend;
use crate::shared_blob_reachability::tier2_key;

/// The calls an S3-compatible object store offers, by key.
pub trait ObjectTier {
    /// The object's bytes, or `None` when there is no such key.
    fn get(&self, key: &str)
    -> impl Future<Output = Result<Option<Vec<u8>>, anyhow::Error>> + Send;

    /// Store `bytes` under `key`.
    fn put(
        &self,
        key: &str,
        bytes: Vec<u8>,
    ) -> impl Future<Output = Result<(), anyhow::Error>> + Send;

    /// Whether `key` exists.
    fn exists(&self, key: &str) -> impl Future<Output = Result<bool, anyhow::Error>> + Send;
}

/// When a write reaches tier 2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WritePolicy {
    /// Upload in the same call; a failed upload fails the commit.
    WriteThrough,
    /// Upload on [`TieredBlobs::flush`].
    WriteBack,
}

/// Counts of what the tiers did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TierStats {
    /// Reads served from tier 1.
    pub local_hits: u64,
    /// Reads served from tier 2 and promoted into tier 1.
    pub promoted: u64,
    /// Tier-2 reads refused because the bytes did not match the hash.
    pub refused_corrupt: u64,
    /// Blobs uploaded to tier 2.
    pub uploaded: u64,
}

/// Local disk first, an object store behind it.
#[derive(Debug)]
pub struct TieredBlobs<L, R> {
    local: L,
    remote: R,
    policy: WritePolicy,
    pending: Mutex<BTreeSet<[u8; 32]>>,
    local_hits: AtomicU64,
    promoted: AtomicU64,
    refused_corrupt: AtomicU64,
    uploaded: AtomicU64,
}

impl<L, R> TieredBlobs<L, R>
where
    L: BlobBackend + Sync,
    R: ObjectTier + Sync,
{
    /// Tier 1 `local` in front of tier 2 `remote`.
    pub const fn new(local: L, remote: R, policy: WritePolicy) -> Self {
        Self {
            local,
            remote,
            policy,
            pending: Mutex::new(BTreeSet::new()),
            local_hits: AtomicU64::new(0),
            promoted: AtomicU64::new(0),
            refused_corrupt: AtomicU64::new(0),
            uploaded: AtomicU64::new(0),
        }
    }

    /// What the tiers have done so far.
    pub fn stats(&self) -> TierStats {
        TierStats {
            local_hits: self.local_hits.load(Ordering::Relaxed),
            promoted: self.promoted.load(Ordering::Relaxed),
            refused_corrupt: self.refused_corrupt.load(Ordering::Relaxed),
            uploaded: self.uploaded.load(Ordering::Relaxed),
        }
    }

    /// Hashes written to tier 1 that tier 2 does not have yet.
    pub fn pending(&self) -> Vec<Hash> {
        self.pending_set()
            .iter()
            .map(|bytes| Hash::from_bytes(*bytes))
            .collect()
    }

    fn pending_set(&self) -> std::sync::MutexGuard<'_, BTreeSet<[u8; 32]>> {
        self.pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    async fn upload(&self, hash: Hash, bytes: Vec<u8>) -> Result<(), anyhow::Error> {
        self.remote.put(&tier2_key(hash.as_bytes()), bytes).await?;
        self.pending_set().remove(hash.as_bytes());
        self.uploaded.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    /// Upload every pending blob. Returns how many were uploaded; a blob
    /// whose upload fails stays pending for the next flush.
    ///
    /// # Errors
    ///
    /// The first tier-1 read error. Upload errors are not returned.
    pub async fn flush(&self) -> Result<usize, anyhow::Error> {
        let pending: Vec<[u8; 32]> = self.pending_set().iter().copied().collect();
        let mut done = 0;
        for bytes in pending {
            let hash = Hash::from_bytes(bytes);
            let Some(blob) = self.local.read(hash).await? else {
                self.pending_set().remove(&bytes);
                continue;
            };
            if self.upload(hash, blob).await.is_ok() {
                done += 1;
            }
        }
        Ok(done)
    }
}

impl<L, R> BlobBackend for TieredBlobs<L, R>
where
    L: BlobBackend + Sync,
    R: ObjectTier + Sync,
{
    async fn has(&self, hash: Hash) -> Result<bool, anyhow::Error> {
        if self.local.has(hash).await? {
            return Ok(true);
        }
        self.remote.exists(&tier2_key(hash.as_bytes())).await
    }

    async fn read(&self, hash: Hash) -> Result<Option<Vec<u8>>, anyhow::Error> {
        if let Some(bytes) = self.local.read(hash).await? {
            self.local_hits.fetch_add(1, Ordering::Relaxed);
            return Ok(Some(bytes));
        }
        let Some(bytes) = self.remote.get(&tier2_key(hash.as_bytes())).await? else {
            return Ok(None);
        };
        if Hash::new(&bytes) != hash {
            self.refused_corrupt.fetch_add(1, Ordering::Relaxed);
            anyhow::bail!("tier-2 object for {hash} does not match its hash");
        }
        let stored = self.local.commit(bytes.clone()).await?;
        if stored != hash {
            anyhow::bail!("tier 1 stored the promoted blob {hash} as {stored}");
        }
        self.promoted.fetch_add(1, Ordering::Relaxed);
        Ok(Some(bytes))
    }

    async fn commit(&self, bytes: Vec<u8>) -> Result<Hash, anyhow::Error> {
        let upload = bytes.clone();
        let hash = self.local.commit(bytes).await?;
        self.pending_set().insert(*hash.as_bytes());
        if self.policy == WritePolicy::WriteThrough {
            self.upload(hash, upload).await?;
        }
        Ok(hash)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::atomic::AtomicBool;

    use super::*;

    #[derive(Debug, Default)]
    struct Local(Mutex<BTreeMap<[u8; 32], Vec<u8>>>);

    impl BlobBackend for Local {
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
    struct Bucket {
        objects: Mutex<BTreeMap<String, Vec<u8>>>,
        down: AtomicBool,
    }

    impl Bucket {
        fn check(&self) -> Result<(), anyhow::Error> {
            if self.down.load(Ordering::SeqCst) {
                anyhow::bail!("bucket unreachable");
            }
            Ok(())
        }
    }

    impl ObjectTier for Bucket {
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

    fn tiers(policy: WritePolicy) -> TieredBlobs<Local, Bucket> {
        TieredBlobs::new(Local::default(), Bucket::default(), policy)
    }

    #[tokio::test]
    async fn write_through_lands_in_both_tiers_under_the_hash_key() {
        let tiers = tiers(WritePolicy::WriteThrough);
        let hash = tiers.commit(b"photo".to_vec()).await.unwrap();
        assert!(tiers.local.has(hash).await.unwrap());
        assert_eq!(
            tiers
                .remote
                .objects
                .lock()
                .unwrap()
                .keys()
                .cloned()
                .collect::<Vec<_>>(),
            vec![hex::encode(hash.as_bytes())]
        );
        assert_eq!(tiers.pending(), Vec::<Hash>::new());
        assert_eq!(tiers.read(hash).await.unwrap(), Some(b"photo".to_vec()));
        assert_eq!(tiers.stats().local_hits, 1);
    }

    #[tokio::test]
    async fn a_tier_two_read_is_verified_and_promoted() {
        let tiers = tiers(WritePolicy::WriteBack);
        let hash = Hash::new(b"old note");
        tiers
            .remote
            .objects
            .lock()
            .unwrap()
            .insert(tier2_key(hash.as_bytes()), b"old note".to_vec());
        assert!(tiers.has(hash).await.unwrap());
        assert_eq!(tiers.read(hash).await.unwrap(), Some(b"old note".to_vec()));
        assert!(tiers.local.has(hash).await.unwrap());
        tiers.read(hash).await.unwrap();
        let stats = tiers.stats();
        assert_eq!((stats.promoted, stats.local_hits), (1, 1));
    }

    #[tokio::test]
    async fn corrupt_tier_two_bytes_are_refused_and_not_kept() {
        let tiers = tiers(WritePolicy::WriteBack);
        let hash = Hash::new(b"real bytes");
        tiers
            .remote
            .objects
            .lock()
            .unwrap()
            .insert(tier2_key(hash.as_bytes()), b"other bytes".to_vec());
        assert!(tiers.read(hash).await.is_err());
        assert!(!tiers.local.has(hash).await.unwrap());
        assert_eq!(tiers.stats().refused_corrupt, 1);
        assert_eq!(tiers.read(Hash::new(b"absent")).await.unwrap(), None);
    }

    #[tokio::test]
    async fn write_back_waits_for_flush_and_failed_uploads_stay_pending() {
        let tiers = tiers(WritePolicy::WriteBack);
        let hash = tiers.commit(b"draft".to_vec()).await.unwrap();
        assert_eq!(tiers.pending(), vec![hash]);
        assert!(tiers.remote.objects.lock().unwrap().is_empty());
        tiers.remote.down.store(true, Ordering::SeqCst);
        assert_eq!(tiers.flush().await.unwrap(), 0);
        assert_eq!(tiers.pending(), vec![hash]);
        tiers.remote.down.store(false, Ordering::SeqCst);
        assert_eq!(tiers.flush().await.unwrap(), 1);
        assert_eq!(tiers.pending(), Vec::<Hash>::new());
        assert_eq!(tiers.stats().uploaded, 1);
    }

    #[tokio::test]
    async fn a_write_through_upload_failure_is_returned_and_retried_by_flush() {
        let tiers = tiers(WritePolicy::WriteThrough);
        tiers.remote.down.store(true, Ordering::SeqCst);
        assert!(tiers.commit(b"report".to_vec()).await.is_err());
        let hash = Hash::new(b"report");
        assert!(tiers.local.has(hash).await.unwrap());
        assert_eq!(tiers.pending(), vec![hash]);
        tiers.remote.down.store(false, Ordering::SeqCst);
        assert_eq!(tiers.flush().await.unwrap(), 1);
        assert!(
            tiers
                .remote
                .exists(&tier2_key(hash.as_bytes()))
                .await
                .unwrap()
        );
    }
}
