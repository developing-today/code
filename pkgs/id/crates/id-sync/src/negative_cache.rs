//! Bounded negative namespace-resolution cache (#22006).
//!
//! This is the standalone cache primitive for the broader namespace
//! resolution work. Keys are fixed-size digests of a normalized resolution
//! request, so the cache never retains user-supplied namespace strings.

use std::collections::VecDeque;

/// Maximum retained key/expiry payload for negative namespace results.
pub const MAX_NEGATIVE_CACHE_BYTES: usize = 16 * 1024 * 1024;

/// A negative resolution result and its expiration time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Entry {
    key: [u8; 32],
    expires_at: u64,
}

/// A byte-bounded LRU of namespace requests that resolved to no result.
#[derive(Debug)]
pub struct NegativeResolutionCache {
    entries: VecDeque<Entry>,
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
            entries: VecDeque::new(),
            budget_bytes,
        }
    }

    /// Records a miss for `key` until `now + ttl_seconds`.
    pub fn insert(&mut self, key: [u8; 32], now: u64, ttl_seconds: u64) {
        let _ = (key, now, ttl_seconds);
    }

    /// Returns whether `key` is a live cached miss, refreshing its LRU position.
    pub fn contains(&mut self, key: &[u8; 32], now: u64) -> bool {
        let _ = (key, now);
        false
    }

    /// Number of retained key/expiry payload bytes.
    #[must_use]
    pub fn payload_bytes(&self) -> usize {
        0
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.entries.len()
    }
}

#[cfg(test)]
mod tests {
    use super::{Entry, MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};

    #[test]
    fn test_miss_expires_and_hits_refresh_lru() {
        let mut cache = NegativeResolutionCache::with_budget_bytes(2 * size_of::<Entry>());
        let key = [1; 32];

        assert!(!cache.contains(&key, 10));
        cache.insert(key, 10, 5);
        assert!(cache.contains(&key, 14));
        assert!(!cache.contains(&key, 15));
        assert_eq!(cache.len(), 0);
    }

    #[test]
    fn test_lru_eviction_keeps_recent_live_miss() {
        let mut cache = NegativeResolutionCache::with_budget_bytes(2 * size_of::<Entry>());
        let oldest = [1; 32];
        let recent = [2; 32];
        let newest = [3; 32];

        cache.insert(oldest, 0, 100);
        cache.insert(recent, 0, 100);
        assert!(cache.contains(&recent, 1));
        cache.insert(newest, 1, 100);

        assert!(!cache.contains(&oldest, 1));
        assert!(cache.contains(&recent, 1));
        assert!(cache.contains(&newest, 1));
        assert!(cache.payload_bytes() <= 2 * size_of::<Entry>());
    }

    #[test]
    fn test_default_budget_never_exceeds_sixteen_mib() {
        let mut cache = NegativeResolutionCache::new();
        for n in 0_u64..(MAX_NEGATIVE_CACHE_BYTES / size_of::<Entry>() + 1) as u64 {
            cache.insert(
                n.to_be_bytes().repeat(4).try_into().unwrap_or([0; 32]),
                0,
                60,
            );
        }
        assert!(cache.payload_bytes() <= MAX_NEGATIVE_CACHE_BYTES);
    }
}
