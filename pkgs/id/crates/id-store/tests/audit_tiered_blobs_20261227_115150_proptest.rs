//! Complementary property-based tests for `id_store::tiered_blobs`.
//!
//! Covers partial per-key `flush()` failures and sorted pending retention,
//! local eviction pruning and tier-1 read-error propagation during `flush()`,
//! fail-closed promotion when tier 1 returns a mismatched hash or commit error,
//! tier-1 short-circuiting of `has()`/`read()` during remote outages, and
//! deduplicated sorted `pending()` / idempotent empty-flush invariants.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Display;
use std::future::Future;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use id_store::content_store::BlobBackend;
use id_store::shared_blob_reachability::tier2_key;
use id_store::tiered_blobs::{ObjectTier, TieredBlobs, WritePolicy};
use iroh_blobs::Hash;
use proptest::prelude::*;
use tokio::runtime::Builder;

fn fail_case(err: impl Display) -> TestCaseError {
    TestCaseError::fail(err.to_string())
}

fn run_async<F: Future>(fut: F) -> Result<F::Output, TestCaseError> {
    let rt = Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(fail_case)?;
    Ok(rt.block_on(fut))
}

#[derive(Debug, Default, Clone)]
struct ControlledLocal {
    blobs: Arc<Mutex<BTreeMap<[u8; 32], Vec<u8>>>>,
    fail_reads: Arc<AtomicBool>,
    fail_commits: Arc<AtomicBool>,
    spoof_commit_hash: Arc<Mutex<Option<Hash>>>,
}

impl ControlledLocal {
    fn evict(&self, hash: Hash) {
        self.blobs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(hash.as_bytes());
    }

    fn set_spoof_commit_hash(&self, hash: Option<Hash>) {
        *self
            .spoof_commit_hash
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = hash;
    }
}

impl BlobBackend for ControlledLocal {
    async fn has(&self, hash: Hash) -> Result<bool, anyhow::Error> {
        Ok(self
            .blobs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains_key(hash.as_bytes()))
    }

    async fn read(&self, hash: Hash) -> Result<Option<Vec<u8>>, anyhow::Error> {
        if self.fail_reads.load(Ordering::SeqCst) {
            anyhow::bail!("injected tier-1 read failure");
        }
        Ok(self
            .blobs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(hash.as_bytes())
            .cloned())
    }

    async fn commit(&self, bytes: Vec<u8>) -> Result<Hash, anyhow::Error> {
        if self.fail_commits.load(Ordering::SeqCst) {
            anyhow::bail!("injected tier-1 commit failure");
        }
        if let Some(spoofed) = *self
            .spoof_commit_hash
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
        {
            return Ok(spoofed);
        }
        let hash = Hash::new(&bytes);
        self.blobs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(*hash.as_bytes(), bytes);
        Ok(hash)
    }
}

#[derive(Debug, Default, Clone)]
struct ControlledRemote {
    objects: Arc<Mutex<BTreeMap<String, Vec<u8>>>>,
    fail_keys: Arc<Mutex<BTreeSet<String>>>,
    down: Arc<AtomicBool>,
    calls: Arc<AtomicUsize>,
}

impl ControlledRemote {
    fn insert_raw(&self, key: String, bytes: Vec<u8>) {
        self.objects
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key, bytes);
    }

    fn contains_key(&self, key: &str) -> bool {
        self.objects
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains_key(key)
    }

    fn set_fail_keys(&self, keys: BTreeSet<String>) {
        *self
            .fail_keys
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = keys;
    }

    fn call_count(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    fn check(&self, key: &str) -> Result<(), anyhow::Error> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.down.load(Ordering::SeqCst) {
            anyhow::bail!("remote tier down");
        }
        if self
            .fail_keys
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(key)
        {
            anyhow::bail!("injected remote failure for {key}");
        }
        Ok(())
    }
}

impl ObjectTier for ControlledRemote {
    async fn get(&self, key: &str) -> Result<Option<Vec<u8>>, anyhow::Error> {
        self.check(key)?;
        Ok(self
            .objects
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(key)
            .cloned())
    }

    async fn put(&self, key: &str, bytes: Vec<u8>) -> Result<(), anyhow::Error> {
        self.check(key)?;
        self.objects
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key.to_owned(), bytes);
        Ok(())
    }

    async fn exists(&self, key: &str) -> Result<bool, anyhow::Error> {
        self.check(key)?;
        Ok(self
            .objects
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains_key(key))
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn flush_partial_per_key_failures_retain_only_failed_hashes_in_sorted_order(
        items in prop::collection::vec(
            (prop::collection::vec(any::<u8>(), 0..=64), any::<bool>()),
            1..=12,
        ),
    ) {
        let local = ControlledLocal::default();
        let remote = ControlledRemote::default();
        let tiers = TieredBlobs::new(local, remote.clone(), WritePolicy::WriteBack);

        let mut fail_flags: BTreeMap<[u8; 32], bool> = BTreeMap::new();
        run_async(async {
            for (payload, should_fail) in &items {
                let hash = tiers.commit(payload.clone()).await.map_err(fail_case)?;
                fail_flags.insert(*hash.as_bytes(), *should_fail);
            }
            Ok::<(), TestCaseError>(())
        })??;

        let failing_keys: BTreeSet<String> = fail_flags
            .iter()
            .filter_map(|(raw, &failed)| failed.then(|| tier2_key(raw)))
            .collect();
        let expected_remaining: Vec<Hash> = fail_flags
            .iter()
            .filter_map(|(raw, &failed)| failed.then(|| Hash::from_bytes(*raw)))
            .collect();
        let expected_first_done = fail_flags.len() - expected_remaining.len();

        remote.set_fail_keys(failing_keys);

        let first_done = run_async(tiers.flush())?.map_err(fail_case)?;
        prop_assert_eq!(first_done, expected_first_done);
        prop_assert_eq!(tiers.pending(), expected_remaining.clone());
        prop_assert_eq!(
            tiers.stats().uploaded,
            u64::try_from(expected_first_done).map_err(fail_case)?
        );

        // Clearing per-key failures lets the next flush upload only the remainder.
        remote.set_fail_keys(BTreeSet::new());
        let second_done = run_async(tiers.flush())?.map_err(fail_case)?;
        prop_assert_eq!(second_done, expected_remaining.len());
        prop_assert!(tiers.pending().is_empty());
        prop_assert_eq!(
            tiers.stats().uploaded,
            u64::try_from(fail_flags.len()).map_err(fail_case)?
        );

        for raw in fail_flags.keys() {
            prop_assert!(remote.contains_key(&tier2_key(raw)));
        }
    }

    #[test]
    fn flush_prunes_evicted_local_blobs_and_aborts_on_local_read_error(
        evicted_blob in prop::collection::vec(any::<u8>(), 1..=64),
        kept_blob in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        prop_assume!(Hash::new(&evicted_blob) != Hash::new(&kept_blob));

        let local = ControlledLocal::default();
        let remote = ControlledRemote::default();
        let tiers = TieredBlobs::new(local.clone(), remote.clone(), WritePolicy::WriteBack);

        let (evicted_hash, kept_hash) = run_async(async {
            let h1 = tiers.commit(evicted_blob).await.map_err(fail_case)?;
            let h2 = tiers.commit(kept_blob).await.map_err(fail_case)?;
            Ok::<(Hash, Hash), TestCaseError>((h1, h2))
        })??;

        // Tier-1 read error aborts flush immediately and preserves pending hashes.
        local.fail_reads.store(true, Ordering::SeqCst);
        let err_res = run_async(tiers.flush())?;
        prop_assert!(err_res.is_err());
        prop_assert_eq!(tiers.pending().len(), 2);
        prop_assert_eq!(tiers.stats().uploaded, 0);
        local.fail_reads.store(false, Ordering::SeqCst);

        // Evicting one local blob before flush prunes it without uploading it.
        local.evict(evicted_hash);
        let done = run_async(tiers.flush())?.map_err(fail_case)?;
        prop_assert_eq!(done, 1);
        prop_assert!(tiers.pending().is_empty());
        prop_assert_eq!(tiers.stats().uploaded, 1);
        prop_assert!(!remote.contains_key(&tier2_key(evicted_hash.as_bytes())));
        prop_assert!(remote.contains_key(&tier2_key(kept_hash.as_bytes())));
    }

    #[test]
    fn promotion_fails_closed_when_local_commit_mismatches_or_errors(
        payload in prop::collection::vec(any::<u8>(), 0..=128),
        wrong_payload in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        let expected_hash = Hash::new(&payload);
        let wrong_hash = Hash::new(&wrong_payload);
        prop_assume!(expected_hash != wrong_hash);

        let local = ControlledLocal::default();
        let remote = ControlledRemote::default();
        remote.insert_raw(tier2_key(expected_hash.as_bytes()), payload.clone());

        let tiers = TieredBlobs::new(local.clone(), remote, WritePolicy::WriteBack);

        // Spoofed mismatched hash returned by tier-1 commit must fail closed.
        local.set_spoof_commit_hash(Some(wrong_hash));
        let spoof_res = run_async(tiers.read(expected_hash))?;
        prop_assert!(spoof_res.is_err());
        prop_assert_eq!(tiers.stats().promoted, 0);
        prop_assert_eq!(tiers.stats().refused_corrupt, 0);
        prop_assert_eq!(tiers.stats().local_hits, 0);

        // Tier-1 commit error must also fail closed without incrementing promoted.
        local.set_spoof_commit_hash(None);
        local.fail_commits.store(true, Ordering::SeqCst);
        let err_res = run_async(tiers.read(expected_hash))?;
        prop_assert!(err_res.is_err());
        prop_assert_eq!(tiers.stats().promoted, 0);
        prop_assert_eq!(tiers.stats().refused_corrupt, 0);

        // Once tier 1 recovers, the same read promotes cleanly.
        local.fail_commits.store(false, Ordering::SeqCst);
        let ok_res = run_async(tiers.read(expected_hash))?.map_err(fail_case)?;
        prop_assert_eq!(ok_res, Some(payload));
        prop_assert_eq!(tiers.stats().promoted, 1);
    }

    #[test]
    fn has_and_read_short_circuit_local_without_touching_unavailable_remote(
        payload in prop::collection::vec(any::<u8>(), 0..=128),
        absent_payload in prop::collection::vec(any::<u8>(), 0..=128),
        reads in 1_usize..=4_usize,
    ) {
        prop_assume!(Hash::new(&payload) != Hash::new(&absent_payload));

        let local = ControlledLocal::default();
        let remote = ControlledRemote::default();
        let tiers = TieredBlobs::new(local, remote.clone(), WritePolicy::WriteBack);

        let hash = run_async(tiers.commit(payload.clone()))?.map_err(fail_case)?;
        let absent_hash = Hash::new(&absent_payload);

        // Take remote down; local hits must never touch remote.
        remote.down.store(true, Ordering::SeqCst);
        run_async(async {
            prop_assert!(tiers.has(hash).await.map_err(fail_case)?);
            for _ in 0..reads {
                let got = tiers.read(hash).await.map_err(fail_case)?;
                prop_assert_eq!(got, Some(payload.clone()));
            }
            Ok::<(), TestCaseError>(())
        })??;

        prop_assert_eq!(remote.call_count(), 0);
        prop_assert_eq!(
            tiers.stats().local_hits,
            u64::try_from(reads).map_err(fail_case)?
        );

        // Absent hash falls through to remote and surfaces the remote outage error.
        let has_absent = run_async(tiers.has(absent_hash))?;
        let read_absent = run_async(tiers.read(absent_hash))?;
        prop_assert!(has_absent.is_err());
        prop_assert!(read_absent.is_err());
        prop_assert_eq!(remote.call_count(), 2);
    }

    #[test]
    fn pending_is_deduplicated_sorted_and_empty_flush_is_noop(
        payloads in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..=32), 1..=10),
        policy_through in any::<bool>(),
    ) {
        let local = ControlledLocal::default();
        let remote = ControlledRemote::default();
        let policy = if policy_through {
            WritePolicy::WriteThrough
        } else {
            WritePolicy::WriteBack
        };
        let tiers = TieredBlobs::new(local.clone(), remote.clone(), policy);

        // Local commit errors never pollute pending.
        local.fail_commits.store(true, Ordering::SeqCst);
        let failed = run_async(tiers.commit(b"never-queued".to_vec()))?;
        prop_assert!(failed.is_err());
        prop_assert!(tiers.pending().is_empty());
        local.fail_commits.store(false, Ordering::SeqCst);

        // Empty flush performs zero remote calls and returns 0.
        let empty_done = run_async(tiers.flush())?.map_err(fail_case)?;
        prop_assert_eq!(empty_done, 0);
        prop_assert_eq!(remote.call_count(), 0);

        // Duplicate commits in WriteBack deduplicate and sort by raw hash bytes.
        if !policy_through {
            let mut expected_raw = BTreeSet::new();
            run_async(async {
                for p in &payloads {
                    let h1 = tiers.commit(p.clone()).await.map_err(fail_case)?;
                    let h2 = tiers.commit(p.clone()).await.map_err(fail_case)?;
                    prop_assert_eq!(h1, h2);
                    expected_raw.insert(*h1.as_bytes());
                }
                Ok::<(), TestCaseError>(())
            })??;

            let pending = tiers.pending();
            let expected: Vec<Hash> = expected_raw.into_iter().map(Hash::from_bytes).collect();
            prop_assert_eq!(&pending, &expected);
            for pair in pending.windows(2) {
                if let [a, b] = pair {
                    prop_assert!(a.as_bytes() < b.as_bytes());
                }
            }
        }
    }
}
