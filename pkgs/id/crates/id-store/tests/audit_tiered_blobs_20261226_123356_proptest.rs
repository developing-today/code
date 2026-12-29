//! Property-based tests for `id_store::tiered_blobs`
//! (`TieredBlobs`, `ObjectTier`, `WritePolicy`, `TierStats`).
//!
//! Producer audit slice: `pkgs/id/crates/id-store/src/tiered_blobs.rs`
//! (Refs #22834, Refs #4405).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use id_store::content_store::BlobBackend;
use id_store::shared_blob_reachability::tier2_key;
use id_store::tiered_blobs::{ObjectTier, TierStats, TieredBlobs, WritePolicy};
use iroh_blobs::Hash;
use proptest::prelude::*;

#[derive(Debug, Default, Clone)]
struct SharedLocal {
    blobs: Arc<Mutex<BTreeMap<[u8; 32], Vec<u8>>>>,
    override_commit_hash: Arc<Mutex<Option<Hash>>>,
}

impl SharedLocal {
    fn insert_raw(&self, hash: Hash, bytes: Vec<u8>) {
        self.blobs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(*hash.as_bytes(), bytes);
    }

    fn remove_raw(&self, hash: Hash) {
        self.blobs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(hash.as_bytes());
    }

    fn contains(&self, hash: Hash) -> bool {
        self.blobs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains_key(hash.as_bytes())
    }

    fn get_bytes(&self, hash: Hash) -> Option<Vec<u8>> {
        self.blobs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(hash.as_bytes())
            .cloned()
    }

    fn set_override_commit_hash(&self, hash: Option<Hash>) {
        *self
            .override_commit_hash
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = hash;
    }
}

impl BlobBackend for SharedLocal {
    async fn has(&self, hash: Hash) -> Result<bool, anyhow::Error> {
        Ok(self.contains(hash))
    }

    async fn read(&self, hash: Hash) -> Result<Option<Vec<u8>>, anyhow::Error> {
        Ok(self.get_bytes(hash))
    }

    async fn commit(&self, bytes: Vec<u8>) -> Result<Hash, anyhow::Error> {
        let real_hash = Hash::new(&bytes);
        self.insert_raw(real_hash, bytes);
        let override_hash = *self
            .override_commit_hash
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        Ok(override_hash.unwrap_or(real_hash))
    }
}

#[derive(Debug, Default, Clone)]
struct SharedRemote {
    objects: Arc<Mutex<BTreeMap<String, Vec<u8>>>>,
    down: Arc<AtomicBool>,
    fail_put_keys: Arc<Mutex<BTreeSet<String>>>,
    get_calls: Arc<AtomicUsize>,
    put_calls: Arc<AtomicUsize>,
    exists_calls: Arc<AtomicUsize>,
}

impl SharedRemote {
    fn set_down(&self, down: bool) {
        self.down.store(down, Ordering::SeqCst);
    }

    fn seed(&self, key: String, bytes: Vec<u8>) {
        self.objects
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key, bytes);
    }

    fn get_raw(&self, key: &str) -> Option<Vec<u8>> {
        self.objects
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(key)
            .cloned()
    }

    fn keys(&self) -> BTreeSet<String> {
        self.objects
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .keys()
            .cloned()
            .collect()
    }

    fn set_fail_put_keys(&self, keys: BTreeSet<String>) {
        *self
            .fail_put_keys
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = keys;
    }

    fn check_up(&self) -> Result<(), anyhow::Error> {
        if self.down.load(Ordering::SeqCst) {
            anyhow::bail!("simulated tier-2 outage");
        }
        Ok(())
    }
}

impl ObjectTier for SharedRemote {
    async fn get(&self, key: &str) -> Result<Option<Vec<u8>>, anyhow::Error> {
        self.get_calls.fetch_add(1, Ordering::SeqCst);
        self.check_up()?;
        Ok(self.get_raw(key))
    }

    async fn put(&self, key: &str, bytes: Vec<u8>) -> Result<(), anyhow::Error> {
        self.put_calls.fetch_add(1, Ordering::SeqCst);
        self.check_up()?;
        if self
            .fail_put_keys
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(key)
        {
            anyhow::bail!("simulated per-key upload failure for {key}");
        }
        self.seed(key.to_owned(), bytes);
        Ok(())
    }

    async fn exists(&self, key: &str) -> Result<bool, anyhow::Error> {
        self.exists_calls.fetch_add(1, Ordering::SeqCst);
        self.check_up()?;
        Ok(self
            .objects
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains_key(key))
    }
}

fn run_async<F>(future: F) -> Result<F::Output, TestCaseError>
where
    F: Future,
{
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|err| TestCaseError::fail(format!("failed to build tokio runtime: {err}")))?;
    Ok(rt.block_on(future))
}

fn payload_strategy() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 0..128)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn write_through_persists_both_tiers_under_hex_digest_key(
        payloads in prop::collection::vec(payload_strategy(), 1..8),
    ) {
        let local = SharedLocal::default();
        let remote = SharedRemote::default();
        let tiers = TieredBlobs::new(local.clone(), remote.clone(), WritePolicy::WriteThrough);

        let expected_uploads = u64::try_from(payloads.len())
            .map_err(|err| TestCaseError::fail(format!("len overflow: {err}")))?;

        run_async(async {
            for payload in &payloads {
                let expected_hash = Hash::new(payload);
                let committed = tiers.commit(payload.clone()).await;
                prop_assert!(committed.is_ok());
                let Ok(hash) = committed else {
                    return Ok(());
                };
                prop_assert_eq!(hash, expected_hash);
                let local_bytes = local.get_bytes(hash);
                prop_assert_eq!(local_bytes.as_deref(), Some(payload.as_slice()));

                let key = tier2_key(hash.as_bytes());
                prop_assert_eq!(key.len(), 64);
                let remote_bytes = remote.get_raw(&key);
                prop_assert_eq!(remote_bytes.as_deref(), Some(payload.as_slice()));
                prop_assert!(tiers.pending().is_empty());

                let read_res = tiers.read(hash).await;
                prop_assert!(read_res.is_ok());
                if let Ok(read_bytes) = read_res {
                    prop_assert_eq!(read_bytes.as_deref(), Some(payload.as_slice()));
                }
            }

            let stats = tiers.stats();
            prop_assert_eq!(
                stats,
                TierStats {
                    local_hits: expected_uploads,
                    promoted: 0,
                    refused_corrupt: 0,
                    uploaded: expected_uploads,
                }
            );
            prop_assert_eq!(remote.get_calls.load(Ordering::SeqCst), 0);
            Ok::<(), TestCaseError>(())
        })??;
    }

    #[test]
    fn write_back_batches_pending_deduplicates_and_flushes_cleanly(
        payloads in prop::collection::vec(payload_strategy(), 1..10),
    ) {
        let local = SharedLocal::default();
        let remote = SharedRemote::default();
        let tiers = TieredBlobs::new(local.clone(), remote.clone(), WritePolicy::WriteBack);

        let mut expected_hashes = BTreeSet::new();
        for payload in &payloads {
            expected_hashes.insert(*Hash::new(payload).as_bytes());
        }
        let expected_sorted: Vec<Hash> = expected_hashes
            .iter()
            .copied()
            .map(Hash::from_bytes)
            .collect();
        let unique_count = expected_sorted.len();
        let unique_u64 = u64::try_from(unique_count)
            .map_err(|err| TestCaseError::fail(format!("len overflow: {err}")))?;

        run_async(async {
            for payload in &payloads {
                let res = tiers.commit(payload.clone()).await;
                prop_assert!(res.is_ok());
            }
            // Re-commit the first payload to exercise deduplication in pending().
            if let Some(first) = payloads.first() {
                let dup = tiers.commit(first.clone()).await;
                prop_assert!(dup.is_ok());
            }

            prop_assert_eq!(remote.put_calls.load(Ordering::SeqCst), 0);
            prop_assert_eq!(tiers.pending(), expected_sorted);

            let flushed = tiers.flush().await;
            prop_assert!(flushed.is_ok());
            if let Ok(count) = flushed {
                prop_assert_eq!(count, unique_count);
            }
            prop_assert!(tiers.pending().is_empty());
            prop_assert_eq!(tiers.stats().uploaded, unique_u64);
            prop_assert_eq!(remote.put_calls.load(Ordering::SeqCst), unique_count);

            let second_flush = tiers.flush().await;
            prop_assert!(second_flush.is_ok());
            if let Ok(count) = second_flush {
                prop_assert_eq!(count, 0);
            }
            prop_assert_eq!(remote.put_calls.load(Ordering::SeqCst), unique_count);
            Ok::<(), TestCaseError>(())
        })??;
    }

    #[test]
    fn has_short_circuits_tier_one_and_falls_back_to_tier_two(
        local_bytes in payload_strategy(),
        remote_bytes in payload_strategy(),
        absent_bytes in payload_strategy(),
    ) {
        let local_hash = Hash::new(&local_bytes);
        let remote_hash = Hash::new(&remote_bytes);
        let absent_hash = Hash::new(&absent_bytes);
        prop_assume!(local_hash != remote_hash);
        prop_assume!(local_hash != absent_hash);
        prop_assume!(remote_hash != absent_hash);

        let local = SharedLocal::default();
        let remote = SharedRemote::default();
        local.insert_raw(local_hash, local_bytes);
        remote.seed(tier2_key(remote_hash.as_bytes()), remote_bytes);

        let tiers = TieredBlobs::new(local.clone(), remote.clone(), WritePolicy::WriteBack);

        run_async(async {
            // Tier-1 presence must short-circuit even while tier 2 is unreachable.
            remote.set_down(true);
            let local_has = tiers.has(local_hash).await;
            prop_assert!(local_has.is_ok());
            if let Ok(present) = local_has {
                prop_assert!(present);
            }
            prop_assert_eq!(remote.exists_calls.load(Ordering::SeqCst), 0);

            // Tier-2 fallback checks remote without promoting into tier 1.
            remote.set_down(false);
            let remote_has = tiers.has(remote_hash).await;
            prop_assert!(remote_has.is_ok());
            if let Ok(present) = remote_has {
                prop_assert!(present);
            }
            let absent_has = tiers.has(absent_hash).await;
            prop_assert!(absent_has.is_ok());
            if let Ok(present) = absent_has {
                prop_assert!(!present);
            }
            prop_assert!(!local.contains(remote_hash));
            prop_assert_eq!(tiers.stats(), TierStats::default());
            Ok::<(), TestCaseError>(())
        })??;
    }

    #[test]
    fn tier_two_read_verifies_promotes_and_caches_in_tier_one(
        payload in payload_strategy(),
    ) {
        let hash = Hash::new(&payload);
        let local = SharedLocal::default();
        let remote = SharedRemote::default();
        remote.seed(tier2_key(hash.as_bytes()), payload.clone());

        let tiers = TieredBlobs::new(local.clone(), remote.clone(), WritePolicy::WriteBack);

        run_async(async {
            let first = tiers.read(hash).await;
            prop_assert!(first.is_ok());
            if let Ok(bytes) = first {
                prop_assert_eq!(bytes.as_deref(), Some(payload.as_slice()));
            }
            let local_bytes = local.get_bytes(hash);
            prop_assert_eq!(local_bytes.as_deref(), Some(payload.as_slice()));
            prop_assert_eq!(tiers.stats().promoted, 1);
            prop_assert_eq!(tiers.stats().local_hits, 0);
            prop_assert_eq!(remote.get_calls.load(Ordering::SeqCst), 1);

            // Second read must hit tier 1 even if tier 2 goes down.
            remote.set_down(true);
            let second = tiers.read(hash).await;
            prop_assert!(second.is_ok());
            if let Ok(bytes) = second {
                prop_assert_eq!(bytes.as_deref(), Some(payload.as_slice()));
            }
            prop_assert_eq!(tiers.stats().promoted, 1);
            prop_assert_eq!(tiers.stats().local_hits, 1);
            prop_assert_eq!(remote.get_calls.load(Ordering::SeqCst), 1);
            Ok::<(), TestCaseError>(())
        })??;
    }

    #[test]
    fn corrupt_tier_two_bytes_are_refused_without_polluting_tier_one(
        expected in payload_strategy(),
        corrupted in payload_strategy(),
    ) {
        let expected_hash = Hash::new(&expected);
        let corrupted_hash = Hash::new(&corrupted);
        prop_assume!(expected_hash != corrupted_hash);

        let local = SharedLocal::default();
        let remote = SharedRemote::default();
        remote.seed(tier2_key(expected_hash.as_bytes()), corrupted);

        let tiers = TieredBlobs::new(local.clone(), remote, WritePolicy::WriteBack);

        run_async(async {
            let res = tiers.read(expected_hash).await;
            prop_assert!(res.is_err());
            prop_assert!(!local.contains(expected_hash));
            prop_assert!(!local.contains(corrupted_hash));
            prop_assert_eq!(
                tiers.stats(),
                TierStats {
                    local_hits: 0,
                    promoted: 0,
                    refused_corrupt: 1,
                    uploaded: 0,
                }
            );
            Ok::<(), TestCaseError>(())
        })??;
    }

    #[test]
    fn write_through_outage_retains_pending_and_recovers_on_flush(
        payloads in prop::collection::vec(payload_strategy(), 1..8),
    ) {
        let local = SharedLocal::default();
        let remote = SharedRemote::default();
        remote.set_down(true);
        let tiers = TieredBlobs::new(local.clone(), remote.clone(), WritePolicy::WriteThrough);

        let mut unique_hashes = BTreeSet::new();
        for payload in &payloads {
            unique_hashes.insert(*Hash::new(payload).as_bytes());
        }
        let unique_count = unique_hashes.len();
        let unique_u64 = u64::try_from(unique_count)
            .map_err(|err| TestCaseError::fail(format!("len overflow: {err}")))?;

        run_async(async {
            for payload in &payloads {
                let hash = Hash::new(payload);
                let res = tiers.commit(payload.clone()).await;
                prop_assert!(res.is_err());
                prop_assert!(local.contains(hash));
            }
            prop_assert_eq!(tiers.pending().len(), unique_count);
            prop_assert_eq!(tiers.stats().uploaded, 0);

            remote.set_down(false);
            let flushed = tiers.flush().await;
            prop_assert!(flushed.is_ok());
            if let Ok(count) = flushed {
                prop_assert_eq!(count, unique_count);
            }
            prop_assert!(tiers.pending().is_empty());
            prop_assert_eq!(tiers.stats().uploaded, unique_u64);
            prop_assert_eq!(remote.keys().len(), unique_count);
            Ok::<(), TestCaseError>(())
        })??;
    }

    #[test]
    fn partial_flush_failure_preserves_failed_subset_only(
        entries in prop::collection::vec((payload_strategy(), any::<bool>()), 1..10),
    ) {
        let local = SharedLocal::default();
        let remote = SharedRemote::default();
        let tiers = TieredBlobs::new(local, remote.clone(), WritePolicy::WriteBack);

        // Deduplicate by hash so each unique blob has a deterministic fail flag.
        let mut by_hash = BTreeMap::new();
        for (payload, should_fail) in entries {
            let hash = Hash::new(&payload);
            by_hash.insert(*hash.as_bytes(), (payload, should_fail));
        }

        let mut fail_keys = BTreeSet::new();
        let mut expected_remaining = Vec::new();
        let mut expected_ok = 0usize;
        for (digest, (_, should_fail)) in &by_hash {
            if *should_fail {
                fail_keys.insert(tier2_key(digest));
                expected_remaining.push(Hash::from_bytes(*digest));
            } else {
                expected_ok += 1;
            }
        }
        remote.set_fail_put_keys(fail_keys);

        let total_u64 = u64::try_from(by_hash.len())
            .map_err(|err| TestCaseError::fail(format!("len overflow: {err}")))?;

        run_async(async {
            for (payload, _) in by_hash.values() {
                let res = tiers.commit(payload.clone()).await;
                prop_assert!(res.is_ok());
            }

            let first_flush = tiers.flush().await;
            prop_assert!(first_flush.is_ok());
            if let Ok(count) = first_flush {
                prop_assert_eq!(count, expected_ok);
            }
            let expected_remaining_len = expected_remaining.len();
            prop_assert_eq!(tiers.pending(), expected_remaining);

            // Recover failing keys and flush the remainder.
            remote.set_fail_put_keys(BTreeSet::new());
            let second_flush = tiers.flush().await;
            prop_assert!(second_flush.is_ok());
            if let Ok(count) = second_flush {
                prop_assert_eq!(count, expected_remaining_len);
            }
            prop_assert!(tiers.pending().is_empty());
            prop_assert_eq!(tiers.stats().uploaded, total_u64);
            Ok::<(), TestCaseError>(())
        })??;
    }

    #[test]
    fn flush_drops_evicted_local_blobs_and_read_rejects_local_hash_mismatch(
        kept_payload in payload_strategy(),
        evicted_payload in payload_strategy(),
        promoted_payload in payload_strategy(),
        wrong_payload in payload_strategy(),
    ) {
        let kept_hash = Hash::new(&kept_payload);
        let evicted_hash = Hash::new(&evicted_payload);
        let promoted_hash = Hash::new(&promoted_payload);
        let wrong_hash = Hash::new(&wrong_payload);
        prop_assume!(kept_hash != evicted_hash);
        prop_assume!(promoted_hash != wrong_hash);

        let local = SharedLocal::default();
        let remote = SharedRemote::default();
        let tiers = TieredBlobs::new(local.clone(), remote.clone(), WritePolicy::WriteBack);

        run_async(async {
            let c1 = tiers.commit(kept_payload).await;
            let c2 = tiers.commit(evicted_payload).await;
            prop_assert!(c1.is_ok());
            prop_assert!(c2.is_ok());

            // Evict one pending blob from tier 1 prior to flush.
            local.remove_raw(evicted_hash);
            let flushed = tiers.flush().await;
            prop_assert!(flushed.is_ok());
            if let Ok(count) = flushed {
                prop_assert_eq!(count, 1);
            }
            prop_assert!(tiers.pending().is_empty());
            prop_assert_eq!(tiers.stats().uploaded, 1);
            prop_assert!(remote.get_raw(&tier2_key(kept_hash.as_bytes())).is_some());
            prop_assert!(remote.get_raw(&tier2_key(evicted_hash.as_bytes())).is_none());

            // Now test tier-1 hash mismatch guard during tier-2 promotion.
            let local_misbehaving = SharedLocal::default();
            local_misbehaving.set_override_commit_hash(Some(wrong_hash));
            let remote_for_promo = SharedRemote::default();
            remote_for_promo.seed(tier2_key(promoted_hash.as_bytes()), promoted_payload);
            let tiers_promo = TieredBlobs::new(
                local_misbehaving,
                remote_for_promo,
                WritePolicy::WriteBack,
            );
            let promo_res = tiers_promo.read(promoted_hash).await;
            prop_assert!(promo_res.is_err());
            prop_assert_eq!(tiers_promo.stats().promoted, 0);
            Ok::<(), TestCaseError>(())
        })??;
    }
}
