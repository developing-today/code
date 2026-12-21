//! LRU planning for untagged fetched blobs retained by `id serve`.
//!
//! Iroh tags remain store roots. The cache planner only considers blobs that
//! have no tag; the current blob-gate reference snapshot protects every
//! world-referenced blob. The runtime holder table is not wired into serve,
//! so this deliberately protects more than the public world's sole copy.

use std::{
    collections::{HashMap, HashSet},
    io::Write as _,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock, PoisonError},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use crate::blob_gate::RefreshingWorlds;
use anyhow::{Context, Result};
use futures_lite::StreamExt;
use id_events::world_access::WorldAccess;
use iroh_blobs::{
    Hash,
    api::{Store, blobs::BlobStatus},
    store::{GcConfig, ProtectCb, ProtectOutcome},
};
use serde::{Deserialize, Serialize};

const LRU_STATE_VERSION: u8 = 1;
const GC_INTERVAL: Duration = Duration::from_secs(300);

/// One untagged blob considered for the fetched-blob cache.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Candidate {
    /// Content hash.
    pub hash: Hash,
    /// Stored bytes. `None` means the backend could not report a safe size.
    pub bytes: Option<u64>,
    /// Last successful serving time in unix milliseconds; unknown use sorts first.
    pub last_used_ms: u64,
    /// True when the current blob-gate reference index names this blob.
    pub world_referenced: bool,
}

/// The result of one deterministic cache-capacity decision.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct EvictionPlan {
    /// Unreferenced candidates that may be removed, in LRU order.
    pub evict: Vec<Hash>,
    /// Referenced or unsized candidates retained conservatively.
    pub retained: Vec<Hash>,
    /// Known bytes in world-referenced candidates that cannot be evicted.
    pub retained_world_bytes: u64,
    /// Candidates whose stored size was unavailable and therefore remain protected.
    pub retained_unknown_count: usize,
    /// Known bytes by which retained content exceeds the configured cap.
    pub over_capacity_bytes: u64,
}

/// LRU use stamps for blobs that have been served successfully.
///
/// The small sidecar is written atomically after each GC pass. A missing
/// stamp means the blob is least-recently-used; it is not evidence that the
/// blob should be deleted if the reference index says it is live.
#[derive(Clone, Debug)]
pub(super) struct BlobLru {
    path: Arc<PathBuf>,
    last_used_ms: Arc<Mutex<HashMap<Hash, u64>>>,
}

#[derive(Deserialize, Serialize)]
struct LruStateFile {
    version: u8,
    entries: Vec<(String, u64)>,
}

impl BlobLru {
    /// Load the sidecar, or start with an empty LRU table if it does not exist.
    pub(super) fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_owned();
        let mut last_used_ms = HashMap::new();
        match std::fs::read(&path) {
            Ok(bytes) => {
                let file: LruStateFile = serde_json::from_slice(&bytes)
                    .with_context(|| format!("parse blob LRU state {}", path.display()))?;
                anyhow::ensure!(
                    file.version == LRU_STATE_VERSION,
                    "unsupported blob LRU state version {} in {}",
                    file.version,
                    path.display()
                );
                for (hash, timestamp) in file.entries {
                    let hash = hash
                        .parse::<Hash>()
                        .with_context(|| format!("parse blob hash in {}", path.display()))?;
                    last_used_ms.insert(hash, timestamp);
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(error)
                    .with_context(|| format!("read blob LRU state {}", path.display()));
            }
        }
        Ok(Self {
            path: Arc::new(path),
            last_used_ms: Arc::new(Mutex::new(last_used_ms)),
        })
    }

    /// Record a successful range-transfer start as a cache use.
    pub(super) fn touch(&self, hash: Hash) {
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| u64::try_from(duration.as_millis()).unwrap_or(u64::MAX))
            .unwrap_or(0);
        self.record_at(hash, now_ms);
    }

    fn record_at(&self, hash: Hash, timestamp_ms: u64) {
        self.last_used_ms
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(hash, timestamp_ms);
    }

    fn last_used_ms(&self, hash: &Hash) -> u64 {
        self.last_used_ms
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(hash)
            .copied()
            .unwrap_or(0)
    }

    fn retain_existing(&self, hashes: &HashSet<Hash>) -> Result<()> {
        let entries = {
            let mut state = self
                .last_used_ms
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            state.retain(|hash, _| hashes.contains(hash));
            let mut entries: Vec<(String, u64)> = state
                .iter()
                .map(|(hash, timestamp)| (hash.to_string(), *timestamp))
                .collect();
            entries.sort_by(|left, right| left.0.cmp(&right.0));
            entries
        };
        let file = LruStateFile {
            version: LRU_STATE_VERSION,
            entries,
        };
        let bytes = serde_json::to_vec(&file)?;
        let parent = self
            .path
            .parent()
            .context("blob LRU state path has no parent directory")?;
        std::fs::create_dir_all(parent)?;
        let mut temporary = self.path.as_os_str().to_owned();
        temporary.push(".tmp");
        let temporary = PathBuf::from(temporary);
        let mut output = std::fs::File::create(&temporary)
            .with_context(|| format!("create blob LRU state {}", temporary.display()))?;
        output.write_all(&bytes)?;
        output.sync_all()?;
        std::fs::rename(&temporary, self.path.as_ref()).with_context(|| {
            format!(
                "replace blob LRU state {} from {}",
                self.path.display(),
                temporary.display()
            )
        })?;
        Ok(())
    }

    /// Observer passed to the blob provider; only started transfers touch LRU.
    pub(super) fn observer(&self) -> Arc<dyn Fn(Hash) + Send + Sync> {
        let lru = self.clone();
        Arc::new(move |hash| lru.touch(hash))
    }
}

/// Select least-recently-used untagged blobs until the remaining byte count
/// is within `max_bytes`. World-referenced and unsized candidates are never
/// evicted. Ties are ordered by hash so the plan is deterministic.
pub(super) fn plan_eviction(candidates: &[Candidate], max_bytes: u64) -> EvictionPlan {
    let mut remaining_bytes = candidates
        .iter()
        .filter_map(|candidate| candidate.bytes)
        .fold(0u64, u64::saturating_add);
    let mut evictable: Vec<Candidate> = candidates
        .iter()
        .copied()
        .filter(|candidate| !candidate.world_referenced && candidate.bytes.is_some())
        .collect();
    evictable.sort_by_key(|candidate| (candidate.last_used_ms, candidate.hash.to_string()));

    let mut plan = EvictionPlan {
        retained_world_bytes: candidates
            .iter()
            .filter(|candidate| candidate.world_referenced)
            .filter_map(|candidate| candidate.bytes)
            .fold(0u64, u64::saturating_add),
        retained_unknown_count: candidates
            .iter()
            .filter(|candidate| candidate.bytes.is_none())
            .count(),
        ..EvictionPlan::default()
    };
    for candidate in evictable {
        if remaining_bytes <= max_bytes {
            break;
        }
        if let Some(bytes) = candidate.bytes {
            remaining_bytes = remaining_bytes.saturating_sub(bytes);
            plan.evict.push(candidate.hash);
        }
    }

    let evicted: HashSet<Hash> = plan.evict.iter().copied().collect();
    plan.retained = candidates
        .iter()
        .filter(|candidate| !evicted.contains(&candidate.hash))
        .map(|candidate| candidate.hash)
        .collect();
    plan.over_capacity_bytes = remaining_bytes.saturating_sub(max_bytes);
    plan
}

/// Build Iroh's periodic mark/sweep hook. Iroh's own tagged roots remain live;
/// this callback adds the LRU survivors and every hash still referenced by
/// the blob-gate snapshot. Any failed list/status/reference read aborts the
/// collection instead of turning uncertainty into deletion.
pub(super) fn gc_config(
    max_bytes: u64,
    lru: BlobLru,
    store: Arc<OnceLock<Store>>,
    worlds: Arc<OnceLock<Arc<RefreshingWorlds>>>,
) -> GcConfig {
    let add_protected: ProtectCb = Arc::new(move |live| {
        let lru = lru.clone();
        let store = store.get().cloned();
        let worlds = worlds.get().cloned();
        Box::pin(async move {
            let (Some(store), Some(worlds)) = (store, worlds) else {
                tracing::warn!(
                    "blob LRU: collection skipped; store or reference snapshot is not ready"
                );
                return ProtectOutcome::Abort;
            };
            let Some(world_snapshot) = worlds.snapshot() else {
                tracing::warn!(
                    "blob LRU: collection skipped; cannot snapshot the world-reference index"
                );
                return ProtectOutcome::Abort;
            };
            let lru_for_task = lru.clone();
            let scan = tokio::spawn(async move {
                let mut protected = HashSet::new();
                let plan = protect_for_gc(
                    &store,
                    world_snapshot.as_ref(),
                    &lru_for_task,
                    max_bytes,
                    &mut protected,
                )
                .await?;
                Ok::<_, anyhow::Error>((plan, protected))
            })
            .await;
            let outcome = match scan {
                Ok(result) => result,
                Err(error) => Err(anyhow::anyhow!("protection scan task failed: {error}")),
            };
            match outcome {
                Ok((plan, protected)) => {
                    if let Err(error) = lru.retain_existing(&plan.existing) {
                        tracing::warn!(%error, "blob LRU: collection skipped; cannot persist use state");
                        return ProtectOutcome::Abort;
                    }
                    live.extend(protected);
                    if plan.plan.over_capacity_bytes > 0 || plan.plan.retained_unknown_count > 0 {
                        tracing::warn!(
                            cap_bytes = max_bytes,
                            retained_world_bytes = plan.plan.retained_world_bytes,
                            over_capacity_bytes = plan.plan.over_capacity_bytes,
                            unknown_size_blobs = plan.plan.retained_unknown_count,
                            selected_for_eviction = plan.plan.evict.len(),
                            "blob LRU: protected content prevents reaching the configured cache cap"
                        );
                    } else {
                        tracing::info!(
                            cap_bytes = max_bytes,
                            selected_for_eviction = plan.plan.evict.len(),
                            "blob LRU: computed cache collection plan"
                        );
                    }
                    ProtectOutcome::Continue
                }
                Err(error) => {
                    tracing::warn!(%error, "blob LRU: collection skipped; protection scan failed");
                    ProtectOutcome::Abort
                }
            }
        })
    });
    GcConfig {
        interval: GC_INTERVAL,
        add_protected: Some(add_protected),
    }
}

struct CollectionPlan {
    plan: EvictionPlan,
    existing: HashSet<Hash>,
}

async fn protect_for_gc(
    store: &Store,
    worlds: &dyn WorldAccess,
    lru: &BlobLru,
    max_bytes: u64,
    live: &mut HashSet<Hash>,
) -> Result<CollectionPlan> {
    let mut tagged = HashSet::new();
    let mut tags = store.tags().list().await?;
    while let Some(tag) = tags.next().await {
        tagged.insert(tag?.hash);
    }
    let mut temporary_tags = store.tags().list_temp_tags().await?;
    while let Some(tag) = temporary_tags.next().await {
        tagged.insert(tag.hash);
    }

    let mut existing = HashSet::new();
    let mut candidates = Vec::new();
    let mut blobs = store.blobs().list().stream().await?;
    while let Some(hash) = blobs.next().await {
        let hash = hash?;
        if tagged.contains(&hash) {
            continue;
        }
        let bytes = match store.status(hash).await? {
            BlobStatus::Complete { size } => Some(size),
            BlobStatus::Partial { size } => size,
            BlobStatus::NotFound => continue,
        };
        existing.insert(hash);
        candidates.push(Candidate {
            hash,
            bytes,
            last_used_ms: lru.last_used_ms(&hash),
            world_referenced: !worlds.worlds_referencing(&hash).is_empty(),
        });
    }
    let plan = plan_eviction(&candidates, max_bytes);
    live.extend(plan.retained.iter().copied());
    Ok(CollectionPlan { plan, existing })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn hash(n: u8) -> Hash {
        Hash::from([n; 32])
    }

    #[test]
    fn test_lru_use_stamps_survive_a_gc_state_flush() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fetched-blob-lru.json");
        let lru = BlobLru::open(&path).unwrap();
        lru.record_at(hash(8), 42);
        lru.retain_existing(&HashSet::from([hash(8)])).unwrap();

        let reopened = BlobLru::open(&path).unwrap();

        assert_eq!(reopened.last_used_ms(&hash(8)), 42);
    }

    #[test]
    fn test_lru_evicts_oldest_unreferenced_until_within_capacity() {
        let oldest = hash(1);
        let newest = hash(2);
        let plan = plan_eviction(
            &[
                Candidate {
                    hash: newest,
                    bytes: Some(6),
                    last_used_ms: 20,
                    world_referenced: false,
                },
                Candidate {
                    hash: oldest,
                    bytes: Some(6),
                    last_used_ms: 10,
                    world_referenced: false,
                },
            ],
            10,
        );

        assert_eq!(plan.evict, [oldest]);
        assert_eq!(plan.retained, [newest]);
        assert_eq!(plan.over_capacity_bytes, 0);
    }

    #[test]
    fn test_world_referenced_copy_is_retained_and_over_capacity_is_reported() {
        let cache = hash(3);
        let only_world_copy = hash(4);
        let plan = plan_eviction(
            &[
                Candidate {
                    hash: cache,
                    bytes: Some(6),
                    last_used_ms: 5,
                    world_referenced: false,
                },
                Candidate {
                    hash: only_world_copy,
                    bytes: Some(8),
                    last_used_ms: 1,
                    world_referenced: true,
                },
            ],
            4,
        );

        assert_eq!(plan.evict, [cache]);
        assert_eq!(plan.retained, [only_world_copy]);
        assert_eq!(plan.retained_world_bytes, 8);
        assert_eq!(plan.over_capacity_bytes, 4);
    }

    #[test]
    fn test_unknown_size_is_retained_instead_of_undercounting_cache_pressure() {
        let unknown = hash(5);
        let plan = plan_eviction(
            &[Candidate {
                hash: unknown,
                bytes: None,
                last_used_ms: 0,
                world_referenced: false,
            }],
            0,
        );

        assert!(plan.evict.is_empty());
        assert_eq!(plan.retained, [unknown]);
        assert_eq!(plan.retained_unknown_count, 1);
        assert_eq!(plan.over_capacity_bytes, 0);
    }

    #[tokio::test]
    async fn test_gc_callback_protects_referenced_blobs_and_newer_cache_entries() {
        let store: Store = iroh_blobs::store::mem::MemStore::new().into();
        let old = store
            .blobs()
            .add_bytes(vec![1; 6])
            .temp_tag()
            .await
            .unwrap()
            .hash();
        let recent = store
            .blobs()
            .add_bytes(vec![2; 6])
            .temp_tag()
            .await
            .unwrap()
            .hash();
        let world = store
            .blobs()
            .add_bytes(vec![3; 8])
            .temp_tag()
            .await
            .unwrap()
            .hash();
        let tagged = store
            .blobs()
            .add_bytes(vec![4; 20])
            .temp_tag()
            .await
            .unwrap()
            .hash();
        store.tags().set("named-file", tagged).await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;

        let dir = tempfile::tempdir().unwrap();
        let lru = BlobLru::open(dir.path().join("fetched-blob-lru.json")).unwrap();
        lru.record_at(old, 1);
        lru.record_at(recent, 2);
        let store_slot = Arc::new(OnceLock::new());
        store_slot.set(store).unwrap();
        let worlds = Arc::new(RefreshingWorlds::new(crate::blob_gate::FoldedWorlds::new(
            crate::groups::worlds::Worlds::empty(),
            HashMap::from([(world, BTreeSet::from(["public:world".to_owned()]))]),
        )));
        let worlds_slot = Arc::new(OnceLock::new());
        worlds_slot.set(worlds).unwrap();
        let config = gc_config(14, lru, store_slot, worlds_slot);
        let mut protected = HashSet::new();

        let verdict = (config.add_protected.unwrap())(&mut protected).await;

        assert!(matches!(verdict, ProtectOutcome::Continue));
        assert!(protected.contains(&recent));
        assert!(protected.contains(&world));
        assert!(!protected.contains(&old));
        assert!(
            !protected.contains(&tagged),
            "Iroh's tag mark roots named content"
        );
    }

    #[tokio::test]
    async fn test_gc_callback_aborts_when_reference_snapshot_is_unavailable() {
        let dir = tempfile::tempdir().unwrap();
        let lru = BlobLru::open(dir.path().join("fetched-blob-lru.json")).unwrap();
        let config = gc_config(0, lru, Arc::new(OnceLock::new()), Arc::new(OnceLock::new()));
        let mut protected = HashSet::new();

        let verdict = (config.add_protected.unwrap())(&mut protected).await;

        assert!(matches!(verdict, ProtectOutcome::Abort));
        assert!(protected.is_empty());
    }

    use proptest::{prop_assert, prop_assert_eq};

    proptest::proptest! {
        #[test]
        fn prop_eviction_never_removes_world_references_and_reports_known_overflow(
            rows in proptest::collection::vec((0u64..10_000, 0u16..2048, proptest::bool::ANY, proptest::bool::ANY), 0..16),
            max_bytes in 0u64..50_000,
        ) {
            let candidates: Vec<Candidate> = rows
                .iter()
                .enumerate()
                .map(|(index, (last_used_ms, bytes, world_referenced, known_size))| Candidate {
                    hash: hash(u8::try_from(index + 1).unwrap()),
                    bytes: known_size.then_some(u64::from(*bytes)),
                    last_used_ms: *last_used_ms,
                    world_referenced: *world_referenced,
                })
                .collect();
            let plan = plan_eviction(&candidates, max_bytes);
            let evicted: HashSet<Hash> = plan.evict.iter().copied().collect();
            let known_world_bytes = candidates
                .iter()
                .filter(|candidate| candidate.world_referenced)
                .filter_map(|candidate| candidate.bytes)
                .sum::<u64>();
            let known_remaining = candidates
                .iter()
                .filter(|candidate| !evicted.contains(&candidate.hash))
                .filter_map(|candidate| candidate.bytes)
                .sum::<u64>();

            for candidate in &candidates {
                if candidate.world_referenced || candidate.bytes.is_none() {
                    prop_assert!(!evicted.contains(&candidate.hash));
                }
            }
            prop_assert_eq!(plan.over_capacity_bytes, known_remaining.saturating_sub(max_bytes));
            if known_world_bytes <= max_bytes {
                prop_assert!(known_remaining <= max_bytes);
            } else {
                for candidate in &candidates {
                    if !candidate.world_referenced && candidate.bytes.is_some() {
                        prop_assert!(evicted.contains(&candidate.hash));
                    }
                }
            }
            let access_by_hash: HashMap<Hash, u64> = candidates
                .iter()
                .map(|candidate| (candidate.hash, candidate.last_used_ms))
                .collect();
            let evicted_accesses: Vec<u64> = plan
                .evict
                .iter()
                .map(|hash| access_by_hash[hash])
                .collect();
            prop_assert!(evicted_accesses.windows(2).all(|pair| pair[0] <= pair[1]));
        }
    }
}
