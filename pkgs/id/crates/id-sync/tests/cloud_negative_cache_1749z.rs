//! Integration tests for `id-sync` bounded negative namespace-resolution caching.

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};

fn digest(id: u64) -> [u8; 32] {
    let mut key = [0_u8; 32];
    key[..8].copy_from_slice(&id.to_be_bytes());
    key
}

#[test]
fn negative_cache_tracks_budget_zero_ttl_and_expiry_boundaries() {
    let mut cache = NegativeResolutionCache::new();
    assert!(cache.is_empty());
    assert_eq!(cache.entry_count(), 0);
    assert_eq!(cache.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
    assert_eq!(cache.payload_bytes(), 0);
    assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);

    let k1 = digest(1);
    let k2 = digest(2);
    cache.insert(k1, 100, 60);
    assert!(!cache.is_empty());
    assert_eq!(cache.entry_count(), 1);
    assert!(cache.payload_bytes() > 0);
    assert_eq!(
        cache.payload_bytes() + cache.remaining_budget_bytes(),
        cache.budget_bytes()
    );

    // Live before expiry, expired at exact boundary `now == expires_at`.
    assert!(cache.contains(&k1, 159));
    assert!(!cache.contains(&k1, 160));
    assert!(cache.is_empty());

    // Zero-TTL insert removes an existing entry and retains nothing.
    cache.insert(k2, 200, 30);
    assert_eq!(cache.entry_count(), 1);
    cache.insert(k2, 205, 0);
    assert!(!cache.contains(&k2, 205));
    assert!(cache.is_empty());
}

#[test]
fn negative_cache_prune_expired_and_clear_reclaim_budget() {
    let mut cache = NegativeResolutionCache::default();
    cache.insert(digest(10), 1_000, 10);
    cache.insert(digest(11), 1_000, 20);
    cache.insert(digest(12), 1_000, 50);
    assert_eq!(cache.entry_count(), 3);

    // At t = 1020, entries expiring at 1010 and 1020 are evicted; 1050 stays live.
    assert_eq!(cache.prune_expired(1_020), 2);
    assert_eq!(cache.entry_count(), 1);
    assert!(cache.contains(&digest(12), 1_020));
    assert_eq!(cache.prune_expired(1_020), 0);

    cache.clear();
    assert!(cache.is_empty());
    assert_eq!(cache.payload_bytes(), 0);
    assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
}
