//! Integration tests for `id_sync::negative_cache` (#22006).

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};

fn digest(id: u64) -> [u8; 32] {
    let mut key = [0_u8; 32];
    key[..8].copy_from_slice(&id.to_be_bytes());
    key
}

#[test]
fn default_budget_metrics_and_clear_invariants() {
    let mut cache = NegativeResolutionCache::default();
    assert!(cache.is_empty());
    assert_eq!(cache.entry_count(), 0);
    assert_eq!(cache.payload_bytes(), 0);
    assert_eq!(cache.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
    assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);

    cache.insert(digest(1), 100, 30);
    cache.insert(digest(2), 100, 60);
    assert!(!cache.is_empty());
    assert_eq!(cache.entry_count(), 2);
    assert!(cache.payload_bytes() > 0);
    assert_eq!(
        cache.remaining_budget_bytes(),
        cache.budget_bytes().saturating_sub(cache.payload_bytes())
    );

    cache.clear();
    assert!(cache.is_empty());
    assert_eq!(cache.entry_count(), 0);
    assert_eq!(cache.payload_bytes(), 0);
    assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
}

#[test]
fn expiry_boundaries_zero_ttl_eviction_and_u64_max_saturation() {
    let mut cache = NegativeResolutionCache::new();
    let k1 = digest(10);
    let k2 = digest(20);

    // Live strictly before expires_at; evicted lazily at exact expires_at.
    cache.insert(k1, 500, 25);
    assert!(cache.contains(&k1, 524));
    assert!(!cache.contains(&k1, 525));
    assert_eq!(cache.entry_count(), 0);

    // Re-inserting with ttl == 0 removes an existing live entry immediately.
    cache.insert(k1, 600, 100);
    assert!(cache.contains(&k1, 610));
    cache.insert(k1, 610, 0);
    assert!(!cache.contains(&k1, 610));
    assert_eq!(cache.entry_count(), 0);

    // Saturating addition near u64::MAX must not wrap around to a small expiry.
    cache.insert(k2, u64::MAX - 5, 100);
    assert!(cache.contains(&k2, u64::MAX - 1));
    assert!(!cache.contains(&k2, u64::MAX));
}

#[test]
fn prune_expired_reclaims_only_stale_entries_and_restores_headroom() {
    let mut cache = NegativeResolutionCache::new();
    cache.insert(digest(1), 1_000, 10); // expires 1010
    cache.insert(digest(2), 1_000, 20); // expires 1020
    cache.insert(digest(3), 1_000, 50); // expires 1050
    let before_bytes = cache.payload_bytes();
    assert_eq!(cache.entry_count(), 3);

    // Pruning before any expiry removes nothing.
    assert_eq!(cache.prune_expired(1_009), 0);
    assert_eq!(cache.entry_count(), 3);

    // Pruning at 1020 removes keys 1 and 2, leaving key 3 live.
    assert_eq!(cache.prune_expired(1_020), 2);
    assert_eq!(cache.entry_count(), 1);
    assert!(cache.payload_bytes() < before_bytes);
    assert!(!cache.contains(&digest(1), 1_020));
    assert!(!cache.contains(&digest(2), 1_020));
    assert!(cache.contains(&digest(3), 1_049));

    // Re-inserting key 3 refreshes its TTL without duplicating entry count.
    cache.insert(digest(3), 1_049, 100);
    assert_eq!(cache.entry_count(), 1);
    assert!(cache.contains(&digest(3), 1_100));
}
