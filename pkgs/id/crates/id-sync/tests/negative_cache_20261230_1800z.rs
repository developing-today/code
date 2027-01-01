//! Integration tests for `id_sync::negative_cache` covering budget accounting,
//! zero-TTL eviction semantics, TTL expiry boundaries, `prune_expired`,
//! `clear`, and saturating timestamp arithmetic.
//!
//! Refs #22006.

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};

fn digest(seed: u8) -> [u8; 32] {
    [seed; 32]
}

#[test]
fn empty_cache_reports_full_budget_and_zero_entries() {
    let mut cache = NegativeResolutionCache::new();
    assert!(cache.is_empty());
    assert_eq!(cache.entry_count(), 0);
    assert_eq!(cache.payload_bytes(), 0);
    assert_eq!(cache.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
    assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
    assert!(!cache.contains(&digest(1), 100));
    assert_eq!(cache.prune_expired(100), 0);
}

#[test]
fn insert_contains_ttl_boundary_and_zero_ttl_removal() {
    let mut cache = NegativeResolutionCache::new();
    let k1 = digest(1);
    let k2 = digest(2);

    cache.insert(k1, 1_000, 60);
    assert!(!cache.is_empty());
    assert_eq!(cache.entry_count(), 1);
    assert!(cache.payload_bytes() > 0);
    assert_eq!(
        cache.payload_bytes() + cache.remaining_budget_bytes(),
        cache.budget_bytes()
    );

    // Live strictly before expires_at (1060), expired at exactly 1060.
    assert!(cache.contains(&k1, 1_000));
    assert!(cache.contains(&k1, 1_059));
    assert!(!cache.contains(&k1, 1_060));
    assert!(cache.is_empty());
    assert_eq!(cache.payload_bytes(), 0);

    // Zero-TTL insert is never retained and removes an existing live entry.
    cache.insert(k2, 2_000, 0);
    assert!(!cache.contains(&k2, 2_000));
    assert_eq!(cache.entry_count(), 0);

    cache.insert(k2, 2_000, 30);
    assert!(cache.contains(&k2, 2_010));
    cache.insert(k2, 2_011, 0);
    assert!(!cache.contains(&k2, 2_011));
    assert_eq!(cache.entry_count(), 0);
}

#[test]
fn overwrite_refreshes_ttl_without_double_counting_bytes() {
    let mut cache = NegativeResolutionCache::new();
    let k = digest(7);

    cache.insert(k, 100, 10);
    let bytes_once = cache.payload_bytes();
    cache.insert(k, 105, 50);
    assert_eq!(cache.entry_count(), 1);
    assert_eq!(cache.payload_bytes(), bytes_once);
    assert!(cache.contains(&k, 154));
    assert!(!cache.contains(&k, 155));
}

#[test]
fn prune_expired_and_clear_reclaim_budget() {
    let mut cache = NegativeResolutionCache::new();
    cache.insert(digest(1), 100, 10); // expires 110
    cache.insert(digest(2), 100, 20); // expires 120
    cache.insert(digest(3), 100, 30); // expires 130
    cache.insert(digest(4), u64::MAX - 5, 100); // saturates at u64::MAX

    assert_eq!(cache.entry_count(), 4);
    assert_eq!(cache.prune_expired(120), 2);
    assert_eq!(cache.entry_count(), 2);
    assert!(!cache.contains(&digest(1), 120));
    assert!(!cache.contains(&digest(2), 120));
    assert!(cache.contains(&digest(3), 120));
    assert!(cache.contains(&digest(4), u64::MAX - 1));

    cache.clear();
    assert!(cache.is_empty());
    assert_eq!(cache.entry_count(), 0);
    assert_eq!(cache.payload_bytes(), 0);
    assert_eq!(cache.remaining_budget_bytes(), cache.budget_bytes());
}
