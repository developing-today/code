#![forbid(unsafe_code)]
//! Integration contract tests for `id_sync::negative_cache` (#22006).
//!
//! Refs #22006

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};

fn digest_key(n: u64) -> [u8; 32] {
    let mut key = [0u8; 32];
    key[..8].copy_from_slice(&n.to_be_bytes());
    key
}

#[test]
fn new_and_default_start_empty_with_16_mib_ceiling() {
    assert_eq!(MAX_NEGATIVE_CACHE_BYTES, 16 * 1024 * 1024);

    let from_new = NegativeResolutionCache::new();
    let from_default = NegativeResolutionCache::default();
    for cache in [from_new, from_default] {
        assert!(cache.is_empty());
        assert_eq!(cache.entry_count(), 0);
        assert_eq!(cache.payload_bytes(), 0);
        assert_eq!(cache.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
        assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
    }
}

#[test]
fn insert_contains_expiry_and_zero_ttl_eviction() {
    let mut cache = NegativeResolutionCache::new();
    let key = digest_key(42);

    assert!(!cache.contains(&key, 100));
    cache.insert(key, 100, 30);
    assert!(!cache.is_empty());
    assert_eq!(cache.entry_count(), 1);
    assert!(cache.payload_bytes() > 0);

    assert!(cache.contains(&key, 100));
    assert!(cache.contains(&key, 129));
    // Strict boundary: at now == expires_at, entry is expired and lazily evicted.
    assert!(!cache.contains(&key, 130));
    assert!(cache.is_empty());
    assert_eq!(cache.entry_count(), 0);
    assert_eq!(cache.payload_bytes(), 0);

    // Re-inserting with a new TTL updates in place without duplicating count.
    cache.insert(key, 200, 10);
    cache.insert(key, 200, 50);
    assert_eq!(cache.entry_count(), 1);
    assert!(cache.contains(&key, 249));

    // Zero TTL immediately removes an existing entry and does not retain it.
    cache.insert(key, 210, 0);
    assert!(cache.is_empty());
    assert!(!cache.contains(&key, 210));
}

#[test]
fn prune_expired_and_clear_reclaim_budget_headroom() {
    let mut cache = NegativeResolutionCache::new();
    let k1 = digest_key(1);
    let k2 = digest_key(2);
    let k3 = digest_key(3);

    cache.insert(k1, 100, 10); // expires 110
    cache.insert(k2, 100, 20); // expires 120
    cache.insert(k3, 100, 50); // expires 150
    assert_eq!(cache.entry_count(), 3);
    let three_bytes = cache.payload_bytes();
    assert_eq!(
        cache.remaining_budget_bytes(),
        cache.budget_bytes() - three_bytes
    );

    assert_eq!(cache.prune_expired(120), 2);
    assert_eq!(cache.entry_count(), 1);
    assert_eq!(cache.prune_expired(120), 0);
    assert!(!cache.contains(&k1, 120));
    assert!(!cache.contains(&k2, 120));
    assert!(cache.contains(&k3, 120));
    assert!(cache.payload_bytes() < three_bytes);

    cache.clear();
    assert!(cache.is_empty());
    assert_eq!(cache.payload_bytes(), 0);
    assert_eq!(cache.remaining_budget_bytes(), cache.budget_bytes());
}

#[test]
fn saturating_expiry_and_linear_budget_accounting() {
    let mut cache = NegativeResolutionCache::new();
    let edge = digest_key(999);
    cache.insert(edge, u64::MAX - 5, 100);
    assert!(cache.contains(&edge, u64::MAX - 1));
    assert!(!cache.contains(&edge, u64::MAX));
    assert!(cache.is_empty());

    for n in 0..50u64 {
        cache.insert(digest_key(n), 1_000, 60);
    }
    assert_eq!(cache.entry_count(), 50);
    assert_eq!(
        cache.payload_bytes() + cache.remaining_budget_bytes(),
        cache.budget_bytes()
    );
}
