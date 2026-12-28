//! Defensive offline-replay verification guards for `id_sync::negative_cache`.
//!
//! Covers zero-TTL non-retention and eviction, exact expiry boundary handling,
//! saturating clock arithmetic against `u64` overflow wrap-around, and byte
//! budget reclamation across `prune_expired` and `clear`.

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};

fn key(byte: u8) -> [u8; 32] {
    [byte; 32]
}

#[test]
fn zero_ttl_is_not_retained_and_evicts_prior_entry() {
    let mut cache = NegativeResolutionCache::new();
    let k = key(0x11);

    cache.insert(k, 1_000, 0);
    assert!(cache.is_empty());
    assert_eq!(cache.entry_count(), 0);
    assert_eq!(cache.payload_bytes(), 0);
    assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
    assert!(!cache.contains(&k, 1_000));

    cache.insert(k, 1_000, 60);
    assert_eq!(cache.entry_count(), 1);
    assert!(cache.contains(&k, 1_059));

    cache.insert(k, 1_010, 0);
    assert!(cache.is_empty());
    assert_eq!(cache.entry_count(), 0);
    assert_eq!(cache.payload_bytes(), 0);
    assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
    assert!(!cache.contains(&k, 1_010));
}

#[test]
fn exact_expiry_boundary_and_clock_saturation_hold() {
    let mut cache = NegativeResolutionCache::new();
    let k_boundary = key(0x22);
    let k_overflow = key(0x33);

    cache.insert(k_boundary, 500, 30);
    assert!(cache.contains(&k_boundary, 529));
    assert!(!cache.contains(&k_boundary, 530));
    assert_eq!(cache.entry_count(), 0);

    // Extreme clock + TTL must saturate to u64::MAX rather than wrapping around.
    cache.insert(k_overflow, u64::MAX - 5, 100);
    assert_eq!(cache.entry_count(), 1);
    assert!(cache.contains(&k_overflow, u64::MAX - 1));
    assert!(!cache.contains(&k_overflow, u64::MAX));
    assert!(cache.is_empty());
}

#[test]
fn prune_expired_reclaims_stale_entries_and_restores_budget() {
    let mut cache = NegativeResolutionCache::new();
    let k_stale_a = key(0x41);
    let k_stale_b = key(0x42);
    let k_live = key(0x43);

    cache.insert(k_stale_a, 100, 10); // expires at 110
    cache.insert(k_stale_b, 100, 20); // expires at 120
    cache.insert(k_live, 100, 60); // expires at 160
    assert_eq!(cache.entry_count(), 3);

    let pruned = cache.prune_expired(120);
    assert_eq!(pruned, 2);
    assert_eq!(cache.entry_count(), 1);
    assert!(!cache.contains(&k_stale_a, 120));
    assert!(!cache.contains(&k_stale_b, 120));
    assert!(cache.contains(&k_live, 120));
    assert_eq!(
        cache.remaining_budget_bytes(),
        cache.budget_bytes() - cache.payload_bytes()
    );
}

#[test]
fn clear_resets_cache_to_empty_full_budget() {
    let mut cache = NegativeResolutionCache::new();
    cache.insert(key(0x51), 10, 100);
    cache.insert(key(0x52), 10, 200);
    assert_eq!(cache.entry_count(), 2);
    assert!(cache.payload_bytes() > 0);

    cache.clear();
    assert!(cache.is_empty());
    assert_eq!(cache.entry_count(), 0);
    assert_eq!(cache.payload_bytes(), 0);
    assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
}
