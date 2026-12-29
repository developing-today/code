//! Complementary property-based audit tests for `id_store::tiered_blobs`.
//!
//! Producer audit slice: `pkgs/id/crates/id-store/src/tiered_blobs.rs`
//! (Refs #22834, Refs #4405).
//!
//! Covers behavioral invariants not exercised by existing `tiered_blobs`
//! property suites:
//! 1. Repeated corrupt tier-2 reads and post-repair promotion recovery.
//! 2. Re-commit idempotency vs. pending re-queuing across `WritePolicy` modes.
//! 3. `has()` error short-circuiting on local failure vs. remote fallback failure.
//! 4. Exact `TierStats` conservation across randomized mixed read/write/flush workloads.
//! 5. Atomic fail-closed behavior when `local.commit()` fails under both policies.
//! 6. Mid-flush `local.read()` error halting order and partial-progress preservation.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Display;
use std::future::Future;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use id_store::content_store::BlobBackend;
use id_store::shared_blob_reachability::tier2_key;
use id_store::tiered_blobs::{ObjectTier, TierStats, TieredBlobs, WritePolicy};
use iroh_blobs::Hash;
use proptest::prelude::*;

fn fail_case(err: impl Display) -> TestCaseError {
    TestCaseError::fail(format!("{err}"))
}

fn run_async<F: Future>(future: F) -> Result<F::Output, TestCaseError> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .map_err(fail_case)?;
    Ok(runtime.block_on(future))
}

#[derive(Debug, Default, Clone)]
struct FaultableLocal {
    blobs: Arc<Mutex<BTreeMap<[u8; 32], Vec<u8>>>>,
    fail_has: Arc<AtomicBool>,
    fail_commit: Arc<AtomicBool>,
    fail_read_hashes: Arc<Mutex<BTreeSet<[u8; 32]>>>,
}

impl FaultableLocal {
    fn lock_blobs(&self) -> std::sync::MutexGuard<'_, BTreeMap<[u8; 32], Vec<u8>>> {
        self.blobs.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn lock_fail_reads(&self) -> std::sync::MutexGuard<'_, BTreeSet<[u8; 32]>> {
        self.fail_read_hashes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn set_fail_has(&self, fail: bool) {
        self.fail_has.store(fail, Ordering::SeqCst);
    }

    fn set_fail_commit(&self, fail: bool) {
        self.fail_commit.store(fail, Ordering::SeqCst);
    }

    fn set_fail_read(&self, hash: Hash) {
        self.lock_fail_reads().insert(*hash.as_bytes());
    }

    fn contains(&self, hash: Hash) -> bool {
        self.lock_blobs().contains_key(hash.as_bytes())
    }
}

impl BlobBackend for FaultableLocal {
    async fn has(&self, hash: Hash) -> Result<bool, anyhow::Error> {
        if self.fail_has.load(Ordering::SeqCst) {
            anyhow::bail!("injected local has failure");
        }
        Ok(self.lock_blobs().contains_key(hash.as_bytes()))
    }

    async fn read(&self, hash: Hash) -> Result<Option<Vec<u8>>, anyhow::Error> {
        if self.lock_fail_reads().contains(hash.as_bytes()) {
            anyhow::bail!("injected local read failure for {hash}");
        }
        Ok(self.lock_blobs().get(hash.as_bytes()).cloned())
    }

    async fn commit(&self, bytes: Vec<u8>) -> Result<Hash, anyhow::Error> {
        if self.fail_commit.load(Ordering::SeqCst) {
            anyhow::bail!("injected local commit failure");
        }
        let hash = Hash::new(&bytes);
        self.lock_blobs().insert(*hash.as_bytes(), bytes);
        Ok(hash)
    }
}

#[derive(Debug, Default, Clone)]
struct InstrumentedRemote {
    objects: Arc<Mutex<BTreeMap<String, Vec<u8>>>>,
    down: Arc<AtomicBool>,
    put_calls: Arc<AtomicUsize>,
    exists_calls: Arc<AtomicUsize>,
}

impl InstrumentedRemote {
    fn lock_objects(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, Vec<u8>>> {
        self.objects.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set_down(&self, down: bool) {
        self.down.store(down, Ordering::SeqCst);
    }

    fn seed(&self, key: String, bytes: Vec<u8>) {
        self.lock_objects().insert(key, bytes);
    }

    fn contains_key(&self, key: &str) -> bool {
        self.lock_objects().contains_key(key)
    }

    fn put_count(&self) -> usize {
        self.put_calls.load(Ordering::SeqCst)
    }

    fn exists_count(&self) -> usize {
        self.exists_calls.load(Ordering::SeqCst)
    }

    fn check_up(&self) -> Result<(), anyhow::Error> {
        if self.down.load(Ordering::SeqCst) {
            anyhow::bail!("injected remote outage");
        }
        Ok(())
    }
}

impl ObjectTier for InstrumentedRemote {
    async fn get(&self, key: &str) -> Result<Option<Vec<u8>>, anyhow::Error> {
        self.check_up()?;
        Ok(self.lock_objects().get(key).cloned())
    }

    async fn put(&self, key: &str, bytes: Vec<u8>) -> Result<(), anyhow::Error> {
        self.put_calls.fetch_add(1, Ordering::SeqCst);
        self.check_up()?;
        self.lock_objects().insert(key.to_owned(), bytes);
        Ok(())
    }

    async fn exists(&self, key: &str) -> Result<bool, anyhow::Error> {
        self.exists_calls.fetch_add(1, Ordering::SeqCst);
        self.check_up()?;
        Ok(self.lock_objects().contains_key(key))
    }
}

fn payload_strategy() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 0..=128)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn repeated_corrupt_reads_recover_cleanly_after_remote_repair(
        authentic in payload_strategy(),
        corrupt_tail in prop::collection::vec(any::<u8>(), 1..=64),
        corrupt_attempts in 1usize..=5,
        local_reads_after_repair in 1usize..=4,
    ) {
        let mut corrupt = authentic.clone();
        corrupt.extend_from_slice(&corrupt_tail);
        prop_assume!(Hash::new(&corrupt) != Hash::new(&authentic));

        let hash = Hash::new(&authentic);
        let key = tier2_key(hash.as_bytes());
        let local = FaultableLocal::default();
        let remote = InstrumentedRemote::default();
        remote.seed(key.clone(), corrupt.clone());
        let tiers = TieredBlobs::new(local.clone(), remote.clone(), WritePolicy::WriteBack);

        run_async(async {
            for attempt in 1..=corrupt_attempts {
                let res = tiers.read(hash).await;
                prop_assert!(res.is_err());
                prop_assert!(!local.contains(hash));
                prop_assert_eq!(tiers.stats().refused_corrupt, attempt as u64);
                prop_assert_eq!(tiers.stats().promoted, 0);
            }

            // Repair tier 2 with authentic bytes; next read promotes to tier 1.
            remote.seed(key.clone(), authentic.clone());
            let promoted = tiers.read(hash).await.map_err(fail_case)?;
            prop_assert_eq!(promoted, Some(authentic.clone()));
            prop_assert!(local.contains(hash));
            prop_assert_eq!(tiers.stats().promoted, 1);
            prop_assert_eq!(tiers.stats().refused_corrupt, corrupt_attempts as u64);

            // Corrupt tier 2 again and take it offline: tier-1 hits must keep succeeding.
            remote.seed(key, corrupt);
            remote.set_down(true);
            for hit in 1..=local_reads_after_repair {
                let cached = tiers.read(hash).await.map_err(fail_case)?;
                prop_assert_eq!(cached, Some(authentic.clone()));
                prop_assert_eq!(tiers.stats().local_hits, hit as u64);
            }
            prop_assert_eq!(tiers.stats().refused_corrupt, corrupt_attempts as u64);
            Ok(())
        })??;
    }

    #[test]
    fn recommit_requeues_in_write_back_and_reuploads_in_write_through(
        payload in payload_strategy(),
        write_through in any::<bool>(),
        repeats in 2usize..=5,
    ) {
        let policy = if write_through {
            WritePolicy::WriteThrough
        } else {
            WritePolicy::WriteBack
        };
        let local = FaultableLocal::default();
        let remote = InstrumentedRemote::default();
        let tiers = TieredBlobs::new(local, remote.clone(), policy);
        let expected_hash = Hash::new(&payload);

        run_async(async {
            for round in 1..=repeats {
                let committed = tiers.commit(payload.clone()).await.map_err(fail_case)?;
                prop_assert_eq!(committed, expected_hash);
                if write_through {
                    prop_assert!(tiers.pending().is_empty());
                    prop_assert_eq!(tiers.stats().uploaded, round as u64);
                    prop_assert_eq!(remote.put_count(), round);
                } else {
                    prop_assert_eq!(tiers.pending(), vec![expected_hash]);
                    let flushed = tiers.flush().await.map_err(fail_case)?;
                    prop_assert_eq!(flushed, 1);
                    prop_assert!(tiers.pending().is_empty());
                    prop_assert_eq!(tiers.stats().uploaded, round as u64);
                    prop_assert_eq!(remote.put_count(), round);
                }
            }
            Ok(())
        })??;
    }

    #[test]
    fn has_propagates_local_error_before_remote_and_remote_error_on_local_miss(
        payload in payload_strategy(),
    ) {
        let hash = Hash::new(&payload);
        let local = FaultableLocal::default();
        let remote = InstrumentedRemote::default();
        let tiers = TieredBlobs::new(local.clone(), remote.clone(), WritePolicy::WriteBack);

        run_async(async {
            // Local error short-circuits before querying remote.
            local.set_fail_has(true);
            let local_err = tiers.has(hash).await;
            prop_assert!(local_err.is_err());
            prop_assert_eq!(remote.exists_count(), 0);

            // When local misses and remote is down, remote error propagates.
            local.set_fail_has(false);
            remote.set_down(true);
            let remote_err = tiers.has(hash).await;
            prop_assert!(remote_err.is_err());
            prop_assert_eq!(remote.exists_count(), 1);
            Ok(())
        })??;
    }

    #[test]
    fn local_commit_failure_is_fail_closed_under_both_policies(
        payload in payload_strategy(),
        write_through in any::<bool>(),
    ) {
        let policy = if write_through {
            WritePolicy::WriteThrough
        } else {
            WritePolicy::WriteBack
        };
        let local = FaultableLocal::default();
        let remote = InstrumentedRemote::default();
        local.set_fail_commit(true);
        let tiers = TieredBlobs::new(local.clone(), remote.clone(), policy);
        let hash = Hash::new(&payload);

        run_async(async {
            let err = tiers.commit(payload).await;
            prop_assert!(err.is_err());
            prop_assert!(!local.contains(hash));
            prop_assert!(tiers.pending().is_empty());
            prop_assert_eq!(remote.put_count(), 0);
            prop_assert_eq!(tiers.stats(), TierStats::default());
            Ok(())
        })??;
    }

    #[test]
    fn mid_flush_local_read_error_preserves_prefix_uploads_and_keeps_suffix_pending(
        raw_payloads in prop::collection::vec(payload_strategy(), 3..=8),
        fail_pos_seed in any::<usize>(),
    ) {
        let mut by_hash: BTreeMap<[u8; 32], Vec<u8>> = BTreeMap::new();
        for bytes in raw_payloads {
            let hash = Hash::new(&bytes);
            by_hash.entry(*hash.as_bytes()).or_insert(bytes);
        }
        prop_assume!(by_hash.len() >= 3);

        let sorted_hashes: Vec<Hash> = by_hash.keys().copied().map(Hash::from_bytes).collect();
        let fail_idx = fail_pos_seed % sorted_hashes.len();
        let fail_hash = sorted_hashes[fail_idx];

        let local = FaultableLocal::default();
        let remote = InstrumentedRemote::default();
        let tiers = TieredBlobs::new(local.clone(), remote.clone(), WritePolicy::WriteBack);

        run_async(async {
            for bytes in by_hash.values() {
                tiers.commit(bytes.clone()).await.map_err(fail_case)?;
            }
            local.set_fail_read(fail_hash);

            let flush_res = tiers.flush().await;
            prop_assert!(flush_res.is_err());

            // Prefix strictly before fail_idx uploaded and cleared from pending.
            for &h in &sorted_hashes[..fail_idx] {
                prop_assert!(remote.contains_key(&tier2_key(h.as_bytes())));
            }
            // fail_hash and everything after it remain pending and un-uploaded.
            for &h in &sorted_hashes[fail_idx..] {
                prop_assert!(!remote.contains_key(&tier2_key(h.as_bytes())));
            }
            prop_assert_eq!(tiers.pending(), sorted_hashes[fail_idx..].to_vec());
            prop_assert_eq!(tiers.stats().uploaded, fail_idx as u64);
            Ok(())
        })??;
    }

    #[test]
    fn tier_stats_conservation_across_mixed_workload(
        local_payloads in prop::collection::vec(payload_strategy(), 1..=5),
        remote_valid in prop::collection::vec(payload_strategy(), 1..=4),
        remote_corrupt in prop::collection::vec(payload_strategy(), 1..=3),
        absent_payloads in prop::collection::vec(payload_strategy(), 1..=3),
    ) {
        let mut seen: BTreeSet<[u8; 32]> = BTreeSet::new();
        let mut unique_local = Vec::new();
        for b in local_payloads {
            if seen.insert(*Hash::new(&b).as_bytes()) {
                unique_local.push(b);
            }
        }
        let mut unique_remote = Vec::new();
        for b in remote_valid {
            if seen.insert(*Hash::new(&b).as_bytes()) {
                unique_remote.push(b);
            }
        }
        let mut unique_corrupt = Vec::new();
        for b in remote_corrupt {
            if seen.insert(*Hash::new(&b).as_bytes()) {
                unique_corrupt.push(b);
            }
        }
        let mut unique_absent = Vec::new();
        for b in absent_payloads {
            if seen.insert(*Hash::new(&b).as_bytes()) {
                unique_absent.push(b);
            }
        }

        let local = FaultableLocal::default();
        let remote = InstrumentedRemote::default();
        let tiers = TieredBlobs::new(local, remote.clone(), WritePolicy::WriteBack);

        run_async(async {
            for b in &unique_local {
                tiers.commit(b.clone()).await.map_err(fail_case)?;
            }
            for b in &unique_remote {
                let h = Hash::new(b);
                remote.seed(tier2_key(h.as_bytes()), b.clone());
            }
            for b in &unique_corrupt {
                let h = Hash::new(b);
                let mut bad = b.clone();
                bad.push(0xA5);
                remote.seed(tier2_key(h.as_bytes()), bad);
            }

            // Read absent hashes: None, zero counter changes.
            for b in &unique_absent {
                let h = Hash::new(b);
                prop_assert_eq!(tiers.read(h).await.map_err(fail_case)?, None);
            }
            prop_assert_eq!(tiers.stats(), TierStats::default());

            // Read local hashes -> local_hits.
            for b in &unique_local {
                let h = Hash::new(b);
                prop_assert_eq!(tiers.read(h).await.map_err(fail_case)?, Some(b.clone()));
            }
            // Read remote valid hashes twice -> promoted once, then local_hits once.
            for b in &unique_remote {
                let h = Hash::new(b);
                prop_assert_eq!(tiers.read(h).await.map_err(fail_case)?, Some(b.clone()));
                prop_assert_eq!(tiers.read(h).await.map_err(fail_case)?, Some(b.clone()));
            }
            // Read corrupt hashes -> refused_corrupt.
            for b in &unique_corrupt {
                let h = Hash::new(b);
                prop_assert!(tiers.read(h).await.is_err());
            }
            // Flush local commits -> uploaded.
            let flushed = tiers.flush().await.map_err(fail_case)?;
            prop_assert_eq!(flushed, unique_local.len());

            let expected = TierStats {
                local_hits: (unique_local.len() + unique_remote.len()) as u64,
                promoted: unique_remote.len() as u64,
                refused_corrupt: unique_corrupt.len() as u64,
                uploaded: unique_local.len() as u64,
            };
            prop_assert_eq!(tiers.stats(), expected);
            Ok(())
        })??;
    }
}
