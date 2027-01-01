//! Integration tests for `id_sync::negative_cache` (#22006).

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};

fn digest_key(seed: u8) -> [u8; 32] {
    let mut key = [0u8; 32];
    key[0] = seed;
    key[31] = seed.wrapping_mul(17);
    key
}

#[test]
fn default_and_new_start_empty_with_full_budget() {
    let a = NegativeResolutionCache::new();
    let b = NegativeResolutionCache::default();

    for cache in [a, b] {
        assert!(cache.is_empty());
        assert_eq!(cache.entry_count(), 0);
        assert_eq!(cache.payload_bytes(), 0);
        assert_eq!(cache.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
        assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
    }
}

#[test]
fn insert_hit_expiry_and_zero_ttl_eviction() {
    let mut cache = NegativeResolutionCache::new();
    let k1 = digest_key(1);
    let k2 = digest_key(2);

    cache.insert(k1, 100, 60);
    assert!(!cache.is_empty());
    assert_eq!(cache.entry_count(), 1);
    assert!(cache.payload_bytes() > 0);
    assert!(cache.contains(&k1, 100));
    assert!(cache.contains(&k1, 159));

    // Expiry boundary is `now >= expires_at` and removes the stale entry.
    assert!(!cache.contains(&k1, 160));
    assert!(cache.is_empty());
    assert_eq!(cache.entry_count(), 0);
    assert_eq!(cache.payload_bytes(), 0);
    assert_eq!(cache.remaining_budget_bytes(), cache.budget_bytes());

    // Zero TTL never retains a new key and removes any existing live entry.
    cache.insert(k2, 200, 0);
    assert!(cache.is_empty());
    cache.insert(k2, 200, 30);
    assert!(cache.contains(&k2, 210));
    cache.insert(k2, 215, 0);
    assert!(!cache.contains(&k2, 215));
    assert!(cache.is_empty());
}

#[test]
fn reinsert_replaces_ttl_without_double_charging_budget() {
    let mut cache = NegativeResolutionCache::new();
    let k = digest_key(7);

    cache.insert(k, 10, 20);
    let bytes_after_first = cache.payload_bytes();
    assert_eq!(cache.entry_count(), 1);

    cache.insert(k, 15, 100);
    assert_eq!(cache.entry_count(), 1);
    assert_eq!(cache.payload_bytes(), bytes_after_first);
    assert!(cache.contains(&k, 114));
    assert!(!cache.contains(&k, 115));
}

#[test]
fn prune_expired_removes_only_stale_entries_and_clear_resets() {
    let mut cache = NegativeResolutionCache::new();
    let k1 = digest_key(11);
    let k2 = digest_key(12);
    let k3 = digest_key(13);

    cache.insert(k1, 100, 10); // expires at 110
    cache.insert(k2, 100, 50); // expires at 150
    cache.insert(k3, 100, 100); // expires at 200
    assert_eq!(cache.entry_count(), 3);

    let removed = cache.prune_expired(150);
    assert_eq!(removed, 2);
    assert_eq!(cache.entry_count(), 1);
    assert!(!cache.contains(&k1, 150));
    assert!(!cache.contains(&k2, 150));
    assert!(cache.contains(&k3, 150));

    // Pruning again at the same timestamp removes nothing.
    assert_eq!(cache.prune_expired(150), 0);

    cache.clear();
    assert!(cache.is_empty());
    assert_eq!(cache.entry_count(), 0);
    assert_eq!(cache.payload_bytes(), 0);
    assert_eq!(cache.remaining_budget_bytes(), cache.budget_bytes());
}

#[test]
fn saturating_expiry_near_u64_max_does_not_wrap() {
    let mut cache = NegativeResolutionCache::new();
    let k = digest_key(99);

    cache.insert(k, u64::MAX - 5, 100);
    assert!(cache.contains(&k, u64::MAX - 1));
    assert!(!cache.contains(&k, u64::MAX));
    assert!(cache.is_empty());
}

#[test]
fn budget_accounting_invariant_holds_across_operations() {
    let mut cache = NegativeResolutionCache::new();
    for i in 0u8..16 {
        let ttl = if i < 8 { 20 } else { 80 };
        cache.insert(digest_key(i), 1000, ttl);
        assert_eq!(
            cache.payload_bytes() + cache.remaining_budget_bytes(),
            cache.budget_bytes()
        );
    }
    assert_eq!(cache.entry_count(), 16);

    for i in 0u8..8 {
        assert!(cache.contains(&digest_key(i), 1010));
    }

    assert_eq!(cache.prune_expired(1020), 8);
    assert_eq!(cache.entry_count(), 8);
    assert_eq!(
        cache.payload_bytes() + cache.remaining_budget_bytes(),
        cache.budget_bytes()
    );

    cache.clear();
    assert_eq!(cache.remaining_budget_bytes(), cache.budget_bytes());
}
