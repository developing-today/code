//! Cloud-scale bounded negative resolution cache TTL overwrite, budget conservation,
//! and multi-wave expiration tests for `id-sync` (Refs #5855, #5781).

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};

fn digest(id: u64) -> [u8; 32] {
    let mut key = [0_u8; 32];
    key[..8].copy_from_slice(&id.to_be_bytes());
    key
}

#[test]
fn negative_cache_overwrite_refreshes_ttl_without_inflating_entry_count_or_bytes() {
    let mut cache = NegativeResolutionCache::new();
    let key = digest(404);

    cache.insert(key, 1_000, 30);
    let initial_bytes = cache.payload_bytes();
    assert_eq!(cache.entry_count(), 1);
    assert!(initial_bytes > 0);
    assert_eq!(
        initial_bytes + cache.remaining_budget_bytes(),
        MAX_NEGATIVE_CACHE_BYTES
    );

    // Overwriting the same digest extends expiry without doubling memory footprint.
    cache.insert(key, 1_020, 60);
    assert_eq!(cache.entry_count(), 1);
    assert_eq!(cache.payload_bytes(), initial_bytes);
    assert!(cache.contains(&key, 1_030));
    assert!(cache.contains(&key, 1_079));
    assert!(!cache.contains(&key, 1_080));
    assert!(cache.is_empty());
    assert_eq!(cache.payload_bytes(), 0);
    assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
}

#[test]
fn negative_cache_multi_wave_pruning_conserves_budget_across_burst_keys() {
    let mut cache = NegativeResolutionCache::default();

    for idx in 1..=20_u64 {
        let ttl = if idx <= 10 { 25 } else { 75 };
        cache.insert(digest(idx), 5_000, ttl);
    }
    assert_eq!(cache.entry_count(), 20);
    assert_eq!(
        cache.payload_bytes() + cache.remaining_budget_bytes(),
        cache.budget_bytes()
    );

    // Wave 1 expires the first 10 entries at t = 5_025.
    assert_eq!(cache.prune_expired(5_025), 10);
    assert_eq!(cache.entry_count(), 10);
    assert!(!cache.contains(&digest(1), 5_025));
    assert!(cache.contains(&digest(11), 5_025));
    assert_eq!(
        cache.payload_bytes() + cache.remaining_budget_bytes(),
        cache.budget_bytes()
    );

    // Wave 2 expires the remaining 10 entries at t = 5_075 and reclaims 100% of budget.
    assert_eq!(cache.prune_expired(5_075), 10);
    assert!(cache.is_empty());
    assert_eq!(cache.payload_bytes(), 0);
    assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
}
