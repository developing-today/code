//! Bounded negative namespace-resolution cache (#22006).
//!
//! This is the standalone cache primitive for the broader namespace
//! resolution work. Keys are fixed-size digests of normalized resolution
//! requests, so the cache never retains user-supplied namespace strings.

use std::collections::{HashMap, VecDeque};

/// Maximum retained budget for negative namespace results.
pub const MAX_NEGATIVE_CACHE_BYTES: usize = 16 * 1024 * 1024;

// Includes the retained request digest and expiry, plus a conservative
// allowance for the two indexes and per-entry allocation overhead.
const ACCOUNTED_BYTES_PER_ENTRY: usize = 160;

/// A negative resolution result and its expiration time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Entry {
    expires_at: u64,
}

/// A byte-bounded LRU of namespace requests that resolved to no result.
#[derive(Debug)]
pub struct NegativeResolutionCache {
    entries: HashMap<[u8; 32], Entry>,
    least_to_most_recent: VecDeque<[u8; 32]>,
    budget_bytes: usize,
}

impl NegativeResolutionCache {
    /// Creates an empty cache with the proposal's fixed 16 MiB limit.
    #[must_use]
    pub fn new() -> Self {
        Self::with_budget_bytes(MAX_NEGATIVE_CACHE_BYTES)
    }

    fn with_budget_bytes(budget_bytes: usize) -> Self {
        Self {
            entries: HashMap::new(),
            least_to_most_recent: VecDeque::new(),
            budget_bytes: budget_bytes.min(MAX_NEGATIVE_CACHE_BYTES),
        }
    }

    /// Records a miss for `key` until `now + ttl_seconds`.
    ///
    /// A zero-TTL result is not retained. Inserting a new result at capacity
    /// evicts the least recently queried entry first.
    pub fn insert(&mut self, key: [u8; 32], now: u64, ttl_seconds: u64) {
        if ttl_seconds == 0 {
            self.remove(&key);
            return;
        }
        if self.budget_bytes < ACCOUNTED_BYTES_PER_ENTRY {
            return;
        }
        let expires_at = now.saturating_add(ttl_seconds);
        self.remove(&key);
        while self.payload_bytes() + ACCOUNTED_BYTES_PER_ENTRY > self.budget_bytes {
            let Some(evicted) = self.least_to_most_recent.pop_front() else {
                break;
            };
            self.entries.remove(&evicted);
        }
        self.entries.insert(key, Entry { expires_at });
        self.least_to_most_recent.push_back(key);
    }

    /// Returns whether `key` is a live cached miss, refreshing its LRU position.
    pub fn contains(&mut self, key: &[u8; 32], now: u64) -> bool {
        let Some(entry) = self.entries.get(key).copied() else {
            return false;
        };
        if now >= entry.expires_at {
            self.remove(key);
            return false;
        }
        self.least_to_most_recent
            .retain(|candidate| candidate != key);
        self.least_to_most_recent.push_back(*key);
        true
    }

    /// Number of bytes charged against the cache's conservative budget.
    #[must_use]
    pub fn payload_bytes(&self) -> usize {
        self.entries.len().saturating_mul(ACCOUNTED_BYTES_PER_ENTRY)
    }

    /// Number of entries currently retained in the negative cache.
    #[must_use]
    pub fn entry_count(&self) -> usize {
        self.entries.len()
    }

    /// Whether the cache currently holds no entries.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Configured byte ceiling for this cache instance.
    #[must_use]
    pub const fn budget_bytes(&self) -> usize {
        self.budget_bytes
    }

    /// Remaining byte headroom before the next insertion triggers LRU eviction.
    #[must_use]
    pub fn remaining_budget_bytes(&self) -> usize {
        self.budget_bytes.saturating_sub(self.payload_bytes())
    }

    /// Eagerly evict all entries expired at or before `now`, returning the number removed.
    pub fn prune_expired(&mut self, now: u64) -> usize {
        let before = self.entries.len();
        self.entries.retain(|_, entry| now < entry.expires_at);
        let removed = before.saturating_sub(self.entries.len());
        if removed > 0 {
            self.least_to_most_recent
                .retain(|key| self.entries.contains_key(key));
        }
        removed
    }

    /// Drop all retained entries from the cache.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.least_to_most_recent.clear();
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.entries.len()
    }

    fn remove(&mut self, key: &[u8; 32]) {
        if self.entries.remove(key).is_some() {
            self.least_to_most_recent
                .retain(|candidate| candidate != key);
        }
    }
}

impl Default for NegativeResolutionCache {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::{ACCOUNTED_BYTES_PER_ENTRY, MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};

    fn key(value: u64) -> [u8; 32] {
        let mut key = [0; 32];
        key[..8].copy_from_slice(&value.to_be_bytes());
        key
    }

    // Oracle: a cache hit is valid only strictly before the recorded expiry.
    #[test]
    fn test_miss_expires_and_hits_refresh_lru() {
        let mut cache = NegativeResolutionCache::with_budget_bytes(2 * ACCOUNTED_BYTES_PER_ENTRY);
        let request = key(1);

        assert!(!cache.contains(&request, 10));
        cache.insert(request, 10, 5);
        assert!(cache.contains(&request, 14));
        assert!(!cache.contains(&request, 15));
        assert_eq!(cache.len(), 0);
    }

    // Oracle: LRU order evicts the least recently queried live key first.
    #[test]
    fn test_lru_eviction_keeps_recent_live_miss() {
        let mut cache = NegativeResolutionCache::with_budget_bytes(2 * ACCOUNTED_BYTES_PER_ENTRY);
        let oldest = key(1);
        let recent = key(2);
        let newest = key(3);

        cache.insert(oldest, 0, 100);
        cache.insert(recent, 0, 100);
        assert!(cache.contains(&recent, 1));
        cache.insert(newest, 1, 100);

        assert!(!cache.contains(&oldest, 1));
        assert!(cache.contains(&recent, 1));
        assert!(cache.contains(&newest, 1));
        assert!(cache.payload_bytes() <= 2 * ACCOUNTED_BYTES_PER_ENTRY);
    }

    // Oracle: retained-entry accounting is bounded by the public 16 MiB contract.
    #[test]
    fn test_default_budget_never_exceeds_sixteen_mib() {
        let mut cache = NegativeResolutionCache::new();
        let capacity = MAX_NEGATIVE_CACHE_BYTES / ACCOUNTED_BYTES_PER_ENTRY;
        for n in 0..=capacity {
            cache.insert(key(n as u64), 0, 60);
        }
        assert_eq!(cache.len(), capacity);
        assert!(cache.payload_bytes() <= MAX_NEGATIVE_CACHE_BYTES);
        assert!(!cache.contains(&key(0), 1));
        assert!(cache.contains(&key(capacity as u64), 1));
    }

    // Oracle: TTL 0 and an entry larger than the configured budget admit no entries.
    #[test]
    fn test_zero_ttl_and_over_budget_configuration_retain_nothing() {
        let mut cache = NegativeResolutionCache::with_budget_bytes(ACCOUNTED_BYTES_PER_ENTRY - 1);
        cache.insert(key(1), 0, 10);
        assert_eq!(cache.len(), 0);

        let mut cache = NegativeResolutionCache::new();
        cache.insert(key(2), 0, 60);
        cache.insert(key(2), 1, 0);
        assert!(!cache.contains(&key(2), 1));
    }

    #[test]
    fn test_prune_expired_and_budget_metrics() {
        let budget = 3 * ACCOUNTED_BYTES_PER_ENTRY;
        let mut cache = NegativeResolutionCache::with_budget_bytes(budget);
        assert!(cache.is_empty());
        assert_eq!(cache.entry_count(), 0);
        assert_eq!(cache.budget_bytes(), budget);
        assert_eq!(cache.remaining_budget_bytes(), budget);

        cache.insert(key(1), 10, 5);
        cache.insert(key(2), 10, 20);
        assert_eq!(cache.entry_count(), 2);
        assert_eq!(cache.remaining_budget_bytes(), ACCOUNTED_BYTES_PER_ENTRY);

        assert_eq!(cache.prune_expired(15), 1);
        assert_eq!(cache.entry_count(), 1);
        assert!(!cache.contains(&key(1), 15));
        assert!(cache.contains(&key(2), 15));
        assert_eq!(
            cache.remaining_budget_bytes(),
            2 * ACCOUNTED_BYTES_PER_ENTRY
        );

        cache.clear();
        assert!(cache.is_empty());
        assert_eq!(cache.remaining_budget_bytes(), budget);
    }

    // Oracle: after every operation, the cache's accounted payload fits its byte budget.
    proptest! {
        #[test]
        fn prop_payload_budget_holds_after_arbitrary_operations(
            operations in prop::collection::vec((0_u8..8, any::<bool>(), 0_u64..30, 0_u64..30), 0..200)
        ) {
            let budget = 4 * ACCOUNTED_BYTES_PER_ENTRY;
            let mut cache = NegativeResolutionCache::with_budget_bytes(budget);
            for (id, insert, now, ttl) in operations {
                if insert {
                    cache.insert(key(u64::from(id)), now, ttl);
                } else {
                    let _ = cache.contains(&key(u64::from(id)), now);
                }
                prop_assert!(cache.payload_bytes() <= budget);
                prop_assert_eq!(cache.payload_bytes(), cache.len() * ACCOUNTED_BYTES_PER_ENTRY);
            }
        }
    }
}
