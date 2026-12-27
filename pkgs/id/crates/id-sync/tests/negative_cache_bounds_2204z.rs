//! Contract tests for bounded negative namespace-resolution cache (`#22006`).
//!
//! Exercises `id_sync::negative_cache::NegativeResolutionCache`: zero-TTL
//! non-retention, expiry boundaries, LRU refresh on hit, budget headroom
//! accounting, and eager `prune_expired`.

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};

fn digest(seed: u8) -> [u8; 32] {
    [seed; 32]
}

#[test]
fn empty_cache_reports_full_budget_and_zero_entries() {
    let cache = NegativeResolutionCache::new();
    assert!(cache.is_empty());
    assert_eq!(cache.entry_count(), 0);
    assert_eq!(cache.payload_bytes(), 0);
    assert_eq!(cache.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
    assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
}

#[test]
fn insert_contains_and_zero_ttl_enforce_exact_expiry_boundaries() {
    let mut cache = NegativeResolutionCache::new();
    let k1 = digest(1);
    let k2 = digest(2);

    cache.insert(k1, 1_000, 0);
    assert!(cache.is_empty());
    assert!(!cache.contains(&k1, 1_000));

    cache.insert(k1, 1_000, 60);
    assert_eq!(cache.entry_count(), 1);
    assert!(!cache.is_empty());
    assert!(cache.payload_bytes() > 0);
    assert_eq!(
        cache.payload_bytes() + cache.remaining_budget_bytes(),
        cache.budget_bytes()
    );

    assert!(cache.contains(&k1, 1_059));
    assert!(!cache.contains(&k1, 1_060));
    assert!(cache.is_empty());

    // Inserting with TTL 0 removes an existing live entry.
    cache.insert(k2, 2_000, 120);
    assert_eq!(cache.entry_count(), 1);
    cache.insert(k2, 2_010, 0);
    assert!(cache.is_empty());
    assert!(!cache.contains(&k2, 2_010));
}

#[test]
fn prune_expired_reclaims_only_expired_entries_and_restores_budget() {
    let mut cache = NegativeResolutionCache::new();
    let short = digest(10);
    let medium = digest(11);
    let long = digest(12);

    cache.insert(short, 100, 10);
    cache.insert(medium, 100, 50);
    cache.insert(long, 100, 200);
    assert_eq!(cache.entry_count(), 3);

    assert_eq!(cache.prune_expired(109), 0);
    assert_eq!(cache.entry_count(), 3);

    assert_eq!(cache.prune_expired(110), 1);
    assert_eq!(cache.entry_count(), 2);
    assert!(!cache.contains(&short, 110));
    assert!(cache.contains(&medium, 110));
    assert!(cache.contains(&long, 110));

    assert_eq!(cache.prune_expired(150), 1);
    assert_eq!(cache.entry_count(), 1);
    assert!(cache.contains(&long, 299));

    assert_eq!(cache.prune_expired(300), 1);
    assert!(cache.is_empty());
    assert_eq!(cache.payload_bytes(), 0);
    assert_eq!(cache.remaining_budget_bytes(), cache.budget_bytes());
}

#[test]
fn reinserting_existing_key_updates_expiry_without_double_counting_bytes() {
    let mut cache = NegativeResolutionCache::new();
    let k = digest(42);

    cache.insert(k, 500, 30);
    let bytes_once = cache.payload_bytes();
    cache.insert(k, 520, 100);

    assert_eq!(cache.entry_count(), 1);
    assert_eq!(cache.payload_bytes(), bytes_once);
    assert!(cache.contains(&k, 619));
    assert!(!cache.contains(&k, 620));
}
