//! Memoised calls of certified-pure, zero-grant functions (#18747,
//! IDEA-0474 from the Track G purity research, #18437).
//!
//! The compiled-world cache ([`crate::world_cache`]) keys compiler
//! output on every declared input and re-verifies every hit; until now
//! no equivalent existed for running code. A level-0 (pure) call with
//! the same artifact, state and input was recomputed every time, on
//! every host.
//!
//! A function call is stateful ([`crate::world_function_host`]: the
//! input is an update event, the output is the view after it, and the
//! call ends with a snapshot), so the memo key is the artifact hash,
//! the interface hash, the hash of the snapshot before the call and
//! the input hash, and the stored value is the output plus the next
//! snapshot. Serving a hit therefore needs no instantiation at all:
//! the caller restores the stored next snapshot into its live
//! instance (when it keeps one) and returns the stored output.
//!
//! Eligibility is narrow and fail-closed. A call is memoised only
//! when the function's used-capability scan is certified pure — the
//! existing scan in [`id_caps::used_caps`], whose `certified_pure`
//! requires a certified scan reaching no impure capability — *and*
//! its grant set is empty. Eligibility is checked at store time and
//! again at lookup time, so a function that gains a grant is never
//! served a value stored before the grant existed, even under the
//! same key.
//!
//! Sharing reuses the compile cache's scopes ([`CacheScope`]: author
//! entries serve only their author; server/public entries serve any
//! author on this host), its LRU eviction over a byte budget, and its
//! hit re-verification: the stored output's BLAKE3 (and the next
//! snapshot's) is re-verified against the entry metadata before the
//! value is served, and a mismatch evicts the entry.
//!
//! Until #18745 pins Wasm determinism, the key also includes the
//! engine configuration and the hardware class, so a value is reused
//! only where it would compute identically. That key component is
//! also why cross-author server scope needs no separate determinism
//! proof here: two hosts (or two engine builds) that could compute
//! differently simply derive different keys.
//!
//! Hits and misses are logged on the `world_pure_memo` tracing
//! target, as the compile cache's callers log on
//! `world_compile_cache` (§7 metering: logged only, no charging).

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::world_cache::{CacheScope, artifact_hash};

/// Default budget for stored memo values (output + next snapshot
/// bytes). Call values are small next to compiled artifacts, so the
/// memo's tier is smaller than the compile cache's 2 GiB.
pub const DEFAULT_MEMO_LRU_BYTES: u64 = 512 * 1024 * 1024;

/// Tracing target hits and misses are logged on.
pub const MEMO_LOG_TARGET: &str = "world_pure_memo";

/// The components that determine a pure call's result. Every hash
/// component is the lowercase hex BLAKE3 digest the call path
/// already computes; `engine_config` and `hardware_class` are the
/// caller's names for its engine configuration and hardware class,
/// hashed into the key like every other component.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoKeyInput {
    /// Content hash of the function's artifact (module bytes).
    pub artifact_hash: String,
    /// Hash of the function's canonical interface descriptor.
    pub interface_hash: String,
    /// Hash of the snapshot before the call (the state the call
    /// starts from; for a fresh instance, the caller derives it from
    /// the init state, e.g. [`crate::world_function_host::FunctionHost`]
    /// hashes the seed under a domain tag).
    pub prior_snapshot_hash: String,
    /// Hash of the call's input (the update event).
    pub input_hash: String,
    /// Engine configuration name/digest, a key component until
    /// #18745 pins Wasm determinism.
    pub engine_config: String,
    /// Hardware class name, a key component until #18745.
    pub hardware_class: String,
}

/// Domain tag of a memo key. Distinct from the compile cache's tags,
/// so a memo key can never equal a world or function compile key.
const MEMO_KEY_DOMAIN: &[u8] = b"id-pure-call-memo-key-v1\0";

/// Derive the memo key from its components: BLAKE3 over the domain
/// tag and each component length-prefixed, in field order.
#[must_use]
pub fn memo_key(input: &MemoKeyInput) -> String {
    fn push(hasher: &mut blake3::Hasher, component: &str) {
        let bytes = component.as_bytes();
        hasher.update(&(bytes.len() as u64).to_le_bytes());
        hasher.update(bytes);
    }
    let mut hasher = blake3::Hasher::new();
    hasher.update(MEMO_KEY_DOMAIN);
    for component in [
        input.artifact_hash.as_str(),
        input.interface_hash.as_str(),
        input.prior_snapshot_hash.as_str(),
        input.input_hash.as_str(),
        input.engine_config.as_str(),
        input.hardware_class.as_str(),
    ] {
        push(&mut hasher, component);
    }
    hasher.finalize().to_hex().to_string()
}

/// Content hash of a call input, snapshot, output or artifact: the
/// same BLAKE3 hex the compile cache stores artifacts under.
#[must_use]
pub fn content_hash(bytes: &[u8]) -> String {
    artifact_hash(bytes)
}

/// Whether one function may be memoised: its used-capability scan is
/// certified pure and its grant set is empty. Constructed by the
/// caller from the scan it already runs; the memo never guesses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoEligibility {
    certified_pure: bool,
    granted: BTreeSet<String>,
}

impl MemoEligibility {
    /// Eligibility from a certified-pure verdict and the function's
    /// granted capability set (the effective list, as the interface
    /// descriptor carries it).
    pub fn new(certified_pure: bool, granted: impl IntoIterator<Item = String>) -> Self {
        Self {
            certified_pure,
            granted: granted.into_iter().collect(),
        }
    }

    /// Eligibility from the existing used-capability scan
    /// ([`id_caps::used_caps::UsedCaps`]): `certified_pure` is the
    /// scan's own verdict — a certified scan that reaches no impure
    /// capability — and `granted` is the function's grant set.
    pub fn from_used_caps(
        used: &id_caps::used_caps::UsedCaps,
        granted: impl IntoIterator<Item = String>,
    ) -> Self {
        Self::new(used.is_certified_pure(), granted)
    }

    /// The scan's certified-pure verdict this eligibility carries.
    #[must_use]
    pub const fn certified_pure(&self) -> bool {
        self.certified_pure
    }

    /// The granted capability set this eligibility carries.
    #[must_use]
    pub const fn granted(&self) -> &BTreeSet<String> {
        &self.granted
    }

    /// Memoisable only when certified pure *and* zero-grant. A `*`
    /// grant is a grant like any other here: never eligible.
    #[must_use]
    pub fn is_eligible(&self) -> bool {
        self.certified_pure && self.granted.is_empty()
    }
}

/// The stored result of one pure call: the view after the update,
/// plus the snapshot the call ended with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoValue {
    /// The function's output (view) for the call.
    pub output: Vec<u8>,
    /// The state snapshot after the call.
    pub next_snapshot: Vec<u8>,
}

impl MemoValue {
    /// Bytes charged against the LRU budget: output plus snapshot.
    fn charged_bytes(&self) -> u64 {
        (self.output.len() as u64).saturating_add(self.next_snapshot.len() as u64)
    }
}

/// One stored entry: the metadata half of the memo. The output and
/// snapshot bytes live separately under their own content hashes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoEntry {
    /// The derived memo key (also the metadata file's name).
    pub key: String,
    /// Author key that caused the call.
    pub author: String,
    /// Sharing scope chosen at store time.
    pub scope: CacheScope,
    /// Content hash the output is stored under; re-verified on a hit.
    pub output_hash: String,
    /// Output length in bytes.
    pub output_bytes: u64,
    /// Content hash the next snapshot is stored under.
    pub next_snapshot_hash: String,
    /// Next-snapshot length in bytes.
    pub next_snapshot_bytes: u64,
    /// Engine configuration component of the key, kept so an
    /// operator can see which configuration a value belongs to.
    pub engine_config: String,
    /// Hardware class component of the key.
    pub hardware_class: String,
    /// Unix seconds when the entry was stored.
    pub created_at: u64,
    /// Unix seconds of the most recent hit (store time until then).
    pub last_hit_at: u64,
    /// Monotonic use counter: the LRU eviction order, as in the
    /// compile cache.
    pub last_used_seq: u64,
}

impl MemoEntry {
    /// Total value bytes this entry charges against the budget.
    fn charged_bytes(&self) -> u64 {
        self.output_bytes.saturating_add(self.next_snapshot_bytes)
    }
}

/// In-memory counters for one memo process lifetime. The durable
/// metering record is the `tracing` log (logged only).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemoStats {
    /// Lookups served from the memo.
    pub hits: u64,
    /// Lookups that found no visible, verified entry.
    pub misses: u64,
    /// Values stored after a miss.
    pub stores: u64,
    /// Entries evicted by LRU pressure.
    pub lru_evictions: u64,
    /// Entries evicted because a stored value failed its
    /// content-hash re-verification on a hit.
    pub corrupt_evictions: u64,
    /// Stores/lookups refused because the function is not eligible
    /// (not certified pure, or holding a grant).
    pub ineligible_refusals: u64,
}

/// What a lookup found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MemoLookup {
    /// Verified value plus the entry it came from. The caller serves
    /// the output and restores `next_snapshot`; the function is not
    /// instantiated.
    Hit {
        /// The stored call result, hash-verified against the entry.
        value: MemoValue,
        /// The entry that served the hit.
        entry: MemoEntry,
    },
    /// No visible, verified entry — or the function is not eligible;
    /// the caller runs the call.
    Miss,
}

/// What a store did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemoStoreOutcome {
    /// The value is in the memo.
    Stored,
    /// The value alone exceeds the LRU budget; nothing was kept.
    Oversize,
    /// The function is not eligible; nothing was kept.
    Ineligible,
}

#[derive(Debug, Default)]
struct MemoIndex {
    entries: BTreeMap<String, MemoEntry>,
    stats: MemoStats,
    next_seq: u64,
}

impl MemoIndex {
    fn next_use_seq(&mut self) -> u64 {
        self.next_seq = self.next_seq.saturating_add(1);
        self.next_seq
    }

    fn total_bytes(&self) -> u64 {
        self.entries
            .values()
            .fold(0_u64, |acc, entry| acc.saturating_add(entry.charged_bytes()))
    }
}

fn now_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

/// The memo store for pure function calls: a directory of
/// content-addressed value blobs plus per-key entry metadata,
/// mirroring [`crate::world_cache::WorldCache`]'s layout.
#[derive(Debug)]
pub struct PureCallMemo {
    root: PathBuf,
    lru_bytes: u64,
    index: Mutex<MemoIndex>,
}

impl PureCallMemo {
    /// Open (creating if needed) the memo rooted at `root` with the
    /// given LRU budget in bytes. Existing entries are re-indexed
    /// from disk; unreadable metadata is skipped, and value blobs no
    /// surviving entry references are swept so a skipped entry cannot
    /// leak bytes outside the budget (the compile cache's #16244
    /// rule, applied here too).
    ///
    /// # Errors
    ///
    /// Fails when the memo directories cannot be created or read.
    pub fn open(root: PathBuf, lru_bytes: u64) -> Result<Self> {
        for dir in [root.join("entries"), root.join("values")] {
            std::fs::create_dir_all(&dir)
                .with_context(|| format!("create memo directory {}", dir.display()))?;
        }
        let mut index = MemoIndex::default();
        let entries_dir = root.join("entries");
        for file in std::fs::read_dir(&entries_dir)
            .with_context(|| format!("read memo entries {}", entries_dir.display()))?
        {
            let path = file?.path();
            if path.extension().is_some_and(|ext| ext == "json")
                && let Ok(text) = std::fs::read_to_string(&path)
                && let Ok(entry) = serde_json::from_str::<MemoEntry>(&text)
            {
                index.next_seq = index.next_seq.max(entry.last_used_seq);
                index.entries.insert(entry.key.clone(), entry);
            }
        }
        // Orphan sweep: a blob no indexed entry references can never
        // be served; reclaim it (and stale staging files) at open.
        let referenced: BTreeSet<&str> = index
            .entries
            .values()
            .flat_map(|entry| {
                [
                    entry.output_hash.as_str(),
                    entry.next_snapshot_hash.as_str(),
                ]
            })
            .collect();
        let values_dir = root.join("values");
        if let Ok(files) = std::fs::read_dir(&values_dir) {
            for file in files.flatten() {
                let path = file.path();
                let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                    continue;
                };
                let is_stale_staging = name.starts_with('.') && name.ends_with(".tmp");
                if referenced.contains(name) || (name.starts_with('.') && !is_stale_staging) {
                    continue;
                }
                if file.file_type().is_ok_and(|kind| kind.is_file()) {
                    let _ = std::fs::remove_file(&path);
                }
            }
        }
        Ok(Self {
            root,
            lru_bytes,
            index: Mutex::new(index),
        })
    }

    /// The LRU budget this memo was opened with.
    #[must_use]
    pub const fn lru_bytes(&self) -> u64 {
        self.lru_bytes
    }

    /// Current counters.
    #[must_use]
    pub fn stats(&self) -> MemoStats {
        self.index
            .lock()
            .map(|index| index.stats)
            .unwrap_or_default()
    }

    /// Number of entries currently indexed.
    #[must_use]
    pub fn entry_count(&self) -> usize {
        self.index.lock().map_or(0, |index| index.entries.len())
    }

    /// Total value bytes currently charged against the budget.
    #[must_use]
    pub fn total_bytes(&self) -> u64 {
        self.index.lock().map_or(0, |index| index.total_bytes())
    }

    /// Whether `entry` may serve a lookup by `author`: author-scope
    /// entries only ever serve their own author; server/public
    /// entries serve any author on this host. (No determinism proof
    /// gate: the key's engine-configuration and hardware-class
    /// components already confine reuse to identical-compute
    /// conditions until #18745.)
    fn visible_to(entry: &MemoEntry, author: &str) -> bool {
        entry.author == author || !matches!(entry.scope, CacheScope::Author)
    }

    /// Look up the value for `input` on behalf of `author`.
    ///
    /// An ineligible function is refused before the index is read:
    /// it is never served from the memo, whatever is stored. A hit
    /// re-verifies both stored blobs against the entry's hashes
    /// before serving; a failed verification evicts the entry and
    /// reports a miss.
    ///
    /// # Errors
    ///
    /// Fails only on unexpected I/O errors reading a present entry's
    /// blobs; a missing blob is a miss, not an error.
    pub fn lookup(
        &self,
        input: &MemoKeyInput,
        author: &str,
        eligibility: &MemoEligibility,
    ) -> Result<MemoLookup> {
        let key = memo_key(input);
        if !eligibility.is_eligible() {
            if let Ok(mut index) = self.index.lock() {
                index.stats.ineligible_refusals = index.stats.ineligible_refusals.saturating_add(1);
                index.stats.misses = index.stats.misses.saturating_add(1);
            }
            tracing::info!(
                target: MEMO_LOG_TARGET,
                outcome = "ineligible",
                %key,
                author,
                "pure-call memo lookup refused: function is not certified pure with an empty grant set"
            );
            return Ok(MemoLookup::Miss);
        }
        let entry = {
            let mut index = self
                .index
                .lock()
                .map_err(|_| anyhow::anyhow!("memo lock poisoned"))?;
            let visible = index
                .entries
                .get(&key)
                .filter(|entry| Self::visible_to(entry, author))
                .cloned();
            let Some(entry) = visible else {
                index.stats.misses = index.stats.misses.saturating_add(1);
                drop(index);
                tracing::info!(
                    target: MEMO_LOG_TARGET,
                    outcome = "miss",
                    %key,
                    author,
                    "pure-call memo miss"
                );
                return Ok(MemoLookup::Miss);
            };
            entry
        };
        let output = match self.read_blob(&entry.output_hash) {
            Ok(Some(bytes)) => bytes,
            Ok(None) => {
                self.evict(&key);
                self.note_miss(&key, author);
                return Ok(MemoLookup::Miss);
            }
            Err(error) => return Err(error),
        };
        let next_snapshot = match self.read_blob(&entry.next_snapshot_hash) {
            Ok(Some(bytes)) => bytes,
            Ok(None) => {
                self.evict(&key);
                self.note_miss(&key, author);
                return Ok(MemoLookup::Miss);
            }
            Err(error) => return Err(error),
        };
        // Hit re-verification: the stored output's hash (and the next
        // snapshot's) must match the entry before anything is served.
        if content_hash(&output) != entry.output_hash
            || output.len() as u64 != entry.output_bytes
            || content_hash(&next_snapshot) != entry.next_snapshot_hash
            || next_snapshot.len() as u64 != entry.next_snapshot_bytes
        {
            self.evict(&key);
            self.note_miss(&key, author);
            return Ok(MemoLookup::Miss);
        }
        if let Ok(mut index) = self.index.lock() {
            index.stats.hits = index.stats.hits.saturating_add(1);
            let seq = index.next_use_seq();
            if let Some(stored) = index.entries.get_mut(&key) {
                stored.last_hit_at = now_seconds();
                stored.last_used_seq = seq;
                let _ = self.write_entry(stored);
            }
        }
        tracing::info!(
            target: MEMO_LOG_TARGET,
            outcome = "hit",
            %key,
            author,
            "pure-call memo hit; function not instantiated"
        );
        Ok(MemoLookup::Hit {
            value: MemoValue {
                output,
                next_snapshot,
            },
            entry,
        })
    }

    fn note_miss(&self, key: &str, author: &str) {
        if let Ok(mut index) = self.index.lock() {
            index.stats.misses = index.stats.misses.saturating_add(1);
        }
        tracing::info!(
            target: MEMO_LOG_TARGET,
            outcome = "miss",
            %key,
            author,
            "pure-call memo miss"
        );
    }

    /// Store a freshly computed call result under its key at the
    /// given scope, then evict least-recently-used entries until the
    /// memo is within budget. The just-stored entry is exempt from
    /// its own eviction pass; a value that alone exceeds the budget
    /// is not kept, and an ineligible function's value is never kept.
    ///
    /// # Errors
    ///
    /// Fails when a blob or the entry metadata cannot be written.
    pub fn store(
        &self,
        input: &MemoKeyInput,
        author: &str,
        scope: CacheScope,
        eligibility: &MemoEligibility,
        value: &MemoValue,
    ) -> Result<MemoStoreOutcome> {
        if !eligibility.is_eligible() {
            if let Ok(mut index) = self.index.lock() {
                index.stats.ineligible_refusals = index.stats.ineligible_refusals.saturating_add(1);
            }
            return Ok(MemoStoreOutcome::Ineligible);
        }
        if value.charged_bytes() > self.lru_bytes {
            return Ok(MemoStoreOutcome::Oversize);
        }
        let output_hash = self.write_blob(&value.output)?;
        let next_snapshot_hash = self.write_blob(&value.next_snapshot)?;
        let now = now_seconds();
        let mut entry = MemoEntry {
            key: memo_key(input),
            author: author.to_owned(),
            scope,
            output_hash,
            output_bytes: value.output.len() as u64,
            next_snapshot_hash,
            next_snapshot_bytes: value.next_snapshot.len() as u64,
            engine_config: input.engine_config.clone(),
            hardware_class: input.hardware_class.clone(),
            created_at: now,
            last_hit_at: now,
            last_used_seq: 0,
        };
        let (evictions, replaced) = {
            let mut index = self
                .index
                .lock()
                .map_err(|_| anyhow::anyhow!("memo lock poisoned"))?;
            entry.last_used_seq = index.next_use_seq();
            self.write_entry(&entry)?;
            index.stats.stores = index.stats.stores.saturating_add(1);
            let replaced = index.entries.insert(entry.key.clone(), entry.clone());
            let mut evicted = Vec::new();
            while index.total_bytes() > self.lru_bytes {
                let victim = index
                    .entries
                    .values()
                    .filter(|candidate| candidate.key != entry.key)
                    .min_by(|left, right| {
                        left.last_used_seq
                            .cmp(&right.last_used_seq)
                            .then(left.key.cmp(&right.key))
                    })
                    .map(|candidate| candidate.key.clone());
                let Some(victim) = victim else {
                    break;
                };
                if let Some(removed) = index.entries.remove(&victim) {
                    index.stats.lru_evictions = index.stats.lru_evictions.saturating_add(1);
                    evicted.push(removed);
                }
            }
            (evicted, replaced)
        };
        for removed in &evictions {
            self.remove_entry_files(removed);
        }
        if let Some(replaced) = &replaced {
            self.drop_blob_if_orphan(&replaced.output_hash);
            self.drop_blob_if_orphan(&replaced.next_snapshot_hash);
        }
        Ok(MemoStoreOutcome::Stored)
    }

    /// Read a value blob by content hash; `None` when it is absent.
    fn read_blob(&self, hash: &str) -> Result<Option<Vec<u8>>> {
        let path = self.root.join("values").join(hash);
        match std::fs::read(&path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error).context(format!("read memo value blob {}", path.display())),
        }
    }

    /// Install a value blob under its content hash, durably (stage,
    /// sync, rename, sync the directory), repairing an existing file
    /// whose bytes do not hash to its name — the compile cache's
    /// store discipline.
    fn write_blob(&self, bytes: &[u8]) -> Result<String> {
        let hash = content_hash(bytes);
        let values_dir = self.root.join("values");
        let path = values_dir.join(&hash);
        let existing_ok =
            std::fs::read(&path).is_ok_and(|existing| content_hash(&existing) == hash);
        if !existing_ok {
            let temp = values_dir.join(format!(".{hash}.tmp"));
            {
                let mut file = std::fs::File::create(&temp)
                    .with_context(|| format!("write memo value blob {}", temp.display()))?;
                std::io::Write::write_all(&mut file, bytes)
                    .with_context(|| format!("write memo value blob {}", temp.display()))?;
                file.sync_all()
                    .with_context(|| format!("sync memo value blob {}", temp.display()))?;
            }
            std::fs::rename(&temp, &path)
                .with_context(|| format!("install memo value blob {}", path.display()))?;
            Self::sync_dir(&values_dir)?;
        }
        Ok(hash)
    }

    fn sync_dir(dir: &std::path::Path) -> Result<()> {
        std::fs::File::open(dir)
            .and_then(|dir_file| dir_file.sync_all())
            .with_context(|| format!("sync memo directory {}", dir.display()))
    }

    fn write_entry(&self, entry: &MemoEntry) -> Result<()> {
        let dir = self.root.join("entries");
        let path = dir.join(format!("{}.json", entry.key));
        let text = serde_json::to_string(entry).context("serialize memo entry")?;
        // Atomic install, mirroring the compile cache (#16244): stage
        // in a sibling temp file and rename over the final name, so a
        // crash mid-write can never leave a torn entry under it.
        let mut staged = tempfile::NamedTempFile::new_in(&dir)
            .with_context(|| format!("stage memo entry in {}", dir.display()))?;
        std::io::Write::write_all(&mut staged, text.as_bytes())
            .with_context(|| format!("write memo entry {}", path.display()))?;
        staged
            .as_file()
            .sync_all()
            .with_context(|| format!("sync memo entry {}", path.display()))?;
        staged
            .persist(&path)
            .map_err(|error| error.error)
            .with_context(|| format!("install memo entry {}", path.display()))?;
        Self::sync_dir(&dir)
    }

    fn remove_entry_files(&self, entry: &MemoEntry) {
        let _ = std::fs::remove_file(
            self.root
                .join("entries")
                .join(format!("{}.json", entry.key)),
        );
        self.drop_blob_if_orphan(&entry.output_hash);
        self.drop_blob_if_orphan(&entry.next_snapshot_hash);
    }

    /// Remove the blob stored under `hash` when no indexed entry
    /// references it any more (as either half of a value).
    fn drop_blob_if_orphan(&self, hash: &str) {
        let still_referenced = self.index.lock().is_ok_and(|index| {
            index
                .entries
                .values()
                .any(|other| other.output_hash == hash || other.next_snapshot_hash == hash)
        });
        if !still_referenced {
            let _ = std::fs::remove_file(self.root.join("values").join(hash));
        }
    }

    /// Evict an entry whose stored value failed verification.
    fn evict(&self, key: &str) {
        let removed = {
            let Ok(mut index) = self.index.lock() else {
                return;
            };
            let removed = index.entries.remove(key);
            if removed.is_some() {
                index.stats.corrupt_evictions = index.stats.corrupt_evictions.saturating_add(1);
            }
            removed
        };
        if let Some(entry) = removed {
            self.remove_entry_files(&entry);
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    fn input(prior: &[u8], call_input: &[u8]) -> MemoKeyInput {
        MemoKeyInput {
            artifact_hash: content_hash(b"module-bytes"),
            interface_hash: content_hash(b"interface-descriptor"),
            prior_snapshot_hash: content_hash(prior),
            input_hash: content_hash(call_input),
            engine_config: "wasmtime-fuelfixed-v1".to_owned(),
            hardware_class: "x86_64".to_owned(),
        }
    }

    fn eligible() -> MemoEligibility {
        MemoEligibility::new(true, [])
    }

    fn stored_value(output: &[u8], next_snapshot: &[u8]) -> MemoValue {
        MemoValue {
            output: output.to_vec(),
            next_snapshot: next_snapshot.to_vec(),
        }
    }

    fn memo(budget: u64) -> (tempfile::TempDir, PureCallMemo) {
        let dir = tempfile::tempdir().unwrap();
        let memo = PureCallMemo::open(dir.path().to_path_buf(), budget).unwrap();
        (dir, memo)
    }

    #[test]
    fn a_hit_serves_the_output_and_next_snapshot() {
        // Oracle: the acceptance criterion itself — a stored value is
        // served whole (output + next snapshot) under its key, with
        // no function instance involved anywhere in this module.
        let (_dir, memo) = memo(DEFAULT_MEMO_LRU_BYTES);
        let key_input = input(b"state-0", b"event-1");
        assert_eq!(
            memo.store(
                &key_input,
                "alice",
                CacheScope::Author,
                &eligible(),
                &stored_value(b"view-1", b"state-1"),
            )
            .unwrap(),
            MemoStoreOutcome::Stored
        );
        match memo.lookup(&key_input, "alice", &eligible()).unwrap() {
            MemoLookup::Hit { value, entry } => {
                assert_eq!(value, stored_value(b"view-1", b"state-1"));
                assert_eq!(entry.key, memo_key(&key_input));
            }
            MemoLookup::Miss => panic!("stored value must hit"),
        }
        assert_eq!(memo.stats().hits, 1);
        // A different input, or a different prior state, is a
        // different call and must miss.
        assert!(matches!(
            memo.lookup(&input(b"state-0", b"event-2"), "alice", &eligible())
                .unwrap(),
            MemoLookup::Miss
        ));
        assert!(matches!(
            memo.lookup(&input(b"state-9", b"event-1"), "alice", &eligible())
                .unwrap(),
            MemoLookup::Miss
        ));
        assert_eq!(memo.stats().misses, 2);
    }

    #[test]
    fn a_granted_function_is_never_served_from_the_memo() {
        // Oracle: acceptance criterion 2 — eligibility requires a
        // certified-pure scan AND an empty grant set, enforced at
        // store time and again at lookup time.
        let (_dir, memo) = memo(DEFAULT_MEMO_LRU_BYTES);
        let key_input = input(b"state-0", b"event-1");
        let granted = MemoEligibility::new(true, ["Clock".to_owned()]);
        assert!(!granted.is_eligible());
        // Store refuses a granted function outright.
        assert_eq!(
            memo.store(
                &key_input,
                "alice",
                CacheScope::Author,
                &granted,
                &stored_value(b"view-1", b"state-1"),
            )
            .unwrap(),
            MemoStoreOutcome::Ineligible
        );
        assert_eq!(memo.entry_count(), 0);
        // Even with a value stored while eligible, a lookup carrying
        // a grant is refused before the index is read.
        memo.store(
            &key_input,
            "alice",
            CacheScope::Author,
            &eligible(),
            &stored_value(b"view-1", b"state-1"),
        )
        .unwrap();
        assert!(matches!(
            memo.lookup(&key_input, "alice", &granted).unwrap(),
            MemoLookup::Miss
        ));
        // An uncertified (or impure) scan is likewise never eligible,
        // even with no grants.
        let uncertified = MemoEligibility::new(false, []);
        assert!(!uncertified.is_eligible());
        assert!(matches!(
            memo.lookup(&key_input, "alice", &uncertified).unwrap(),
            MemoLookup::Miss
        ));
        assert_eq!(memo.stats().ineligible_refusals, 3);
        assert_eq!(memo.stats().hits, 0);
    }

    #[test]
    fn eligibility_follows_the_used_capability_scan() {
        // Oracle: `from_used_caps` carries the scan's own verdict —
        // a certified scan reaching only pure names is eligible with
        // no grants; a scan reaching an impure name is not.
        use id_caps::used_caps::UsedCaps;
        let pure = UsedCaps::new_for_test(
            ["Key".to_owned()].into_iter().collect(),
            true,
            ["main".to_owned()].into_iter().collect(),
            false,
            BTreeSet::new(),
        )
        .unwrap();
        assert!(MemoEligibility::from_used_caps(&pure, []).is_eligible());
        let impure = UsedCaps::new_for_test(
            ["time.now".to_owned()].into_iter().collect(),
            true,
            ["main".to_owned()].into_iter().collect(),
            false,
            BTreeSet::new(),
        )
        .unwrap();
        assert!(!MemoEligibility::from_used_caps(&impure, []).is_eligible());
    }

    #[test]
    fn a_hit_reverifies_the_stored_output_and_evicts_on_mismatch() {
        // Oracle: acceptance criterion 3 — corrupting the stored
        // output blob turns the hit into a miss and evicts the entry.
        let (dir, memo) = memo(DEFAULT_MEMO_LRU_BYTES);
        let key_input = input(b"state-0", b"event-1");
        memo.store(
            &key_input,
            "alice",
            CacheScope::Author,
            &eligible(),
            &stored_value(b"view-1", b"state-1"),
        )
        .unwrap();
        let blob = dir.path().join("values").join(content_hash(b"view-1"));
        std::fs::write(&blob, b"tampered-view").unwrap();
        assert!(matches!(
            memo.lookup(&key_input, "alice", &eligible()).unwrap(),
            MemoLookup::Miss
        ));
        assert_eq!(memo.stats().corrupt_evictions, 1);
        assert_eq!(memo.entry_count(), 0);
    }

    #[test]
    fn the_key_includes_engine_config_and_hardware_class_until_18745() {
        // Oracle: acceptance criterion 4 — the same call under a
        // different engine configuration or hardware class derives a
        // different key and misses.
        let (_dir, memo) = memo(DEFAULT_MEMO_LRU_BYTES);
        let key_input = input(b"state-0", b"event-1");
        memo.store(
            &key_input,
            "alice",
            CacheScope::Author,
            &eligible(),
            &stored_value(b"view-1", b"state-1"),
        )
        .unwrap();
        let mut other_engine = key_input.clone();
        other_engine.engine_config = "wasmtime-other-v2".to_owned();
        assert_ne!(memo_key(&other_engine), memo_key(&key_input));
        assert!(matches!(
            memo.lookup(&other_engine, "alice", &eligible()).unwrap(),
            MemoLookup::Miss
        ));
        let mut other_hardware = key_input.clone();
        other_hardware.hardware_class = "aarch64".to_owned();
        assert_ne!(memo_key(&other_hardware), memo_key(&key_input));
        assert!(matches!(
            memo.lookup(&other_hardware, "alice", &eligible()).unwrap(),
            MemoLookup::Miss
        ));
    }

    #[test]
    fn scopes_gate_cross_author_hits_like_the_compile_cache() {
        // Oracle: author scope serves only its author; server scope
        // serves any author on the host.
        let (_dir, memo) = memo(DEFAULT_MEMO_LRU_BYTES);
        let key_input = input(b"state-0", b"event-1");
        memo.store(
            &key_input,
            "alice",
            CacheScope::Author,
            &eligible(),
            &stored_value(b"view-1", b"state-1"),
        )
        .unwrap();
        assert!(matches!(
            memo.lookup(&key_input, "bob", &eligible()).unwrap(),
            MemoLookup::Miss
        ));
        memo.store(
            &key_input,
            "alice",
            CacheScope::Server,
            &eligible(),
            &stored_value(b"view-1", b"state-1"),
        )
        .unwrap();
        assert!(matches!(
            memo.lookup(&key_input, "bob", &eligible()).unwrap(),
            MemoLookup::Hit { .. }
        ));
    }

    #[test]
    fn lru_evicts_the_least_recently_used_value() {
        // Oracle: the compile cache's eviction rule — over budget,
        // the least recently used entry goes first (the just-stored
        // entry is exempt from its own pass). Three 16-byte values
        // under a 40-byte budget: storing the third must evict
        // exactly one, and touching the first beforehand makes the
        // second the victim.
        let (_dir, memo) = memo(40);
        let first = input(b"state-0", b"event-1");
        let second = input(b"state-0", b"event-2");
        let third = input(b"state-0", b"event-3");
        for (key_input, view) in [
            (&first, b"view-1111".as_slice()),
            (&second, b"view-2222".as_slice()),
        ] {
            memo.store(
                key_input,
                "alice",
                CacheScope::Author,
                &eligible(),
                &stored_value(view, b"state-11"),
            )
            .unwrap();
        }
        assert!(matches!(
            memo.lookup(&first, "alice", &eligible()).unwrap(),
            MemoLookup::Hit { .. }
        ));
        memo.store(
            &third,
            "alice",
            CacheScope::Author,
            &eligible(),
            &stored_value(b"view-3333", b"state-33"),
        )
        .unwrap();
        assert_eq!(memo.stats().lru_evictions, 1);
        assert_eq!(memo.entry_count(), 2);
        assert!(matches!(
            memo.lookup(&second, "alice", &eligible()).unwrap(),
            MemoLookup::Miss
        ));
        assert!(matches!(
            memo.lookup(&first, "alice", &eligible()).unwrap(),
            MemoLookup::Hit { .. }
        ));
        assert!(matches!(
            memo.lookup(&third, "alice", &eligible()).unwrap(),
            MemoLookup::Hit { .. }
        ));
    }

    #[test]
    fn entries_survive_a_reopen() {
        // Oracle: the store is durable — a value stored by one memo
        // process is served by the next one over the same root.
        let dir = tempfile::tempdir().unwrap();
        let key_input = input(b"state-0", b"event-1");
        {
            let memo =
                PureCallMemo::open(dir.path().to_path_buf(), DEFAULT_MEMO_LRU_BYTES).unwrap();
            memo.store(
                &key_input,
                "alice",
                CacheScope::Author,
                &eligible(),
                &stored_value(b"view-1", b"state-1"),
            )
            .unwrap();
        }
        let memo = PureCallMemo::open(dir.path().to_path_buf(), DEFAULT_MEMO_LRU_BYTES).unwrap();
        assert!(matches!(
            memo.lookup(&key_input, "alice", &eligible()).unwrap(),
            MemoLookup::Hit { value: served, .. } if served == stored_value(b"view-1", b"state-1")
        ));
    }

    proptest::proptest! {
        #[test]
        fn prop_memo_key_is_deterministic_hex_and_boundary_sensitive(
            a in "[a-z0-9]{0,16}",
            b in "[a-z0-9]{1,16}",
            prior in "[a-z0-9]{0,16}",
            call_in in "[a-z0-9]{0,16}",
            engine in "[a-z0-9_-]{0,12}",
            hw in "[a-z0-9_-]{0,12}",
        ) {
            let first = MemoKeyInput {
                artifact_hash: a.clone(),
                interface_hash: b.clone(),
                prior_snapshot_hash: prior.clone(),
                input_hash: call_in.clone(),
                engine_config: engine.clone(),
                hardware_class: hw.clone(),
            };
            let k1 = memo_key(&first);
            let k2 = memo_key(&first);
            proptest::prop_assert_eq!(&k1, &k2);
            proptest::prop_assert_eq!(k1.len(), 64);
            proptest::prop_assert!(k1.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')));

            // Length-prefixing separates adjacent fields even when concatenation matches.
            let mut shifted_a = a;
            let mut chars = b.chars();
            if let Some(ch) = chars.next() {
                shifted_a.push(ch);
                let shifted_b: String = chars.collect();
                let second = MemoKeyInput {
                    artifact_hash: shifted_a,
                    interface_hash: shifted_b,
                    prior_snapshot_hash: prior,
                    input_hash: call_in,
                    engine_config: engine,
                    hardware_class: hw,
                };
                proptest::prop_assert_ne!(k1, memo_key(&second));
            }
        }

        #[test]
        fn prop_memo_entry_json_roundtrip_and_saturating_charged_bytes(
            key in "[a-f0-9]{1,16}",
            author in "[a-z0-9_-]{1,12}",
            scope_idx in 0_u8..3_u8,
            output_bytes in proptest::prelude::any::<u64>(),
            next_snapshot_bytes in proptest::prelude::any::<u64>(),
            created_at in proptest::prelude::any::<u64>(),
            last_hit_at in proptest::prelude::any::<u64>(),
            last_used_seq in proptest::prelude::any::<u64>(),
        ) {
            let scope = match scope_idx {
                0 => CacheScope::Author,
                1 => CacheScope::Server,
                _ => CacheScope::Public,
            };
            let entry = MemoEntry {
                key,
                author,
                scope,
                output_hash: content_hash(b"out"),
                output_bytes,
                next_snapshot_hash: content_hash(b"snap"),
                next_snapshot_bytes,
                engine_config: "engine-v1".to_owned(),
                hardware_class: "x86_64".to_owned(),
                created_at,
                last_hit_at,
                last_used_seq,
            };
            let json = serde_json::to_string(&entry).unwrap();
            let decoded: MemoEntry = serde_json::from_str(&json).unwrap();
            proptest::prop_assert_eq!(&decoded, &entry);
            proptest::prop_assert_eq!(
                decoded.charged_bytes(),
                output_bytes.saturating_add(next_snapshot_bytes)
            );
        }

        #[test]
        fn prop_memo_index_totals_and_seq_saturate_without_overflow(
            sizes in proptest::collection::vec(
                (proptest::prelude::any::<u64>(), proptest::prelude::any::<u64>()),
                0..8,
            ),
            initial_seq in (u64::MAX - 4)..=u64::MAX,
        ) {
            let mut index = MemoIndex {
                next_seq: initial_seq,
                ..MemoIndex::default()
            };
            let mut expected_total = 0_u64;
            for (idx, (out_len, snap_len)) in sizes.into_iter().enumerate() {
                let seq = index.next_use_seq();
                proptest::prop_assert!(seq >= initial_seq);
                let key = format!("k{idx}");
                expected_total = expected_total
                    .saturating_add(out_len.saturating_add(snap_len));
                index.entries.insert(
                    key.clone(),
                    MemoEntry {
                        key,
                        author: "alice".to_owned(),
                        scope: CacheScope::Author,
                        output_hash: content_hash(b"o"),
                        output_bytes: out_len,
                        next_snapshot_hash: content_hash(b"s"),
                        next_snapshot_bytes: snap_len,
                        engine_config: "e".to_owned(),
                        hardware_class: "h".to_owned(),
                        created_at: 0,
                        last_hit_at: 0,
                        last_used_seq: seq,
                    },
                );
            }
            proptest::prop_assert_eq!(index.total_bytes(), expected_total);
        }

        #[test]
        fn prop_memo_eligibility_is_strictly_fail_closed(
            certified_pure in proptest::prelude::any::<bool>(),
            grants in proptest::collection::vec("[a-z.*_]{1,8}", 0..5),
        ) {
            let empty_grants = grants.is_empty();
            let eligibility = MemoEligibility::new(certified_pure, grants);
            proptest::prop_assert_eq!(eligibility.certified_pure(), certified_pure);
            proptest::prop_assert_eq!(eligibility.is_eligible(), certified_pure && empty_grants);
        }
    }

    proptest::proptest! {
        #![proptest_config(proptest::prelude::ProptestConfig::with_cases(24))]

        #[test]
        fn prop_pure_call_memo_budget_scope_and_reopen_invariants(
            budget in 8_u64..96_u64,
            ops in proptest::collection::vec(
                (
                    0_u8..6_u8,
                    proptest::collection::vec(proptest::prelude::any::<u8>(), 0..32),
                    proptest::collection::vec(proptest::prelude::any::<u8>(), 0..32),
                    0_u8..3_u8,
                ),
                1..8,
            ),
        ) {
            let dir = tempfile::tempdir().unwrap();
            let memo = PureCallMemo::open(dir.path().to_path_buf(), budget).unwrap();
            let mut stored_keys = Vec::new();
            for (tag, out, snap, scope_idx) in ops {
                let key_input = input(b"state-0", &[tag]);
                let scope = match scope_idx {
                    0 => CacheScope::Author,
                    1 => CacheScope::Server,
                    _ => CacheScope::Public,
                };
                let value = MemoValue {
                    output: out,
                    next_snapshot: snap,
                };
                let outcome = memo
                    .store(&key_input, "alice", scope, &eligible(), &value)
                    .unwrap();
                if value.charged_bytes() > budget {
                    proptest::prop_assert_eq!(outcome, MemoStoreOutcome::Oversize);
                } else {
                    proptest::prop_assert_eq!(outcome, MemoStoreOutcome::Stored);
                    proptest::prop_assert!(memo.total_bytes() <= budget);
                    // Scope isolation check for another author.
                    let bob_lookup = memo.lookup(&key_input, "bob", &eligible()).unwrap();
                    if matches!(scope, CacheScope::Author) {
                        proptest::prop_assert!(matches!(bob_lookup, MemoLookup::Miss));
                    } else {
                        proptest::prop_assert!(matches!(
                            bob_lookup,
                            MemoLookup::Hit { value: ref served, .. } if served == &value
                        ), "expected a memo hit for the stored value");
                    }
                    stored_keys.push((key_input, value));
                }
            }
            let expected_count = memo.entry_count();
            let expected_bytes = memo.total_bytes();
            drop(memo);

            let reopened = PureCallMemo::open(dir.path().to_path_buf(), budget).unwrap();
            proptest::prop_assert_eq!(reopened.entry_count(), expected_count);
            proptest::prop_assert_eq!(reopened.total_bytes(), expected_bytes);
            proptest::prop_assert!(reopened.total_bytes() <= budget);
        }
    }
}
