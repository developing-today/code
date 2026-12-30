//! Integration tests for `id_sync::negative_cache` byte-budget accounting,
//! TTL expiry boundaries, zero-TTL removal, eager pruning, and clearing
//! (Refs #22006).

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};

fn digest(seed: u8) -> [u8; 32] {
    [seed; 32]
}

#[test]
fn empty_cache_reports_full_budget_headroom() {
    let cache = NegativeResolutionCache::new();
    assert!(cache.is_empty());
    assert_eq!(cache.entry_count(), 0);
    assert_eq!(cache.payload_bytes(), 0);
    assert_eq!(cache.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
    assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
}

#[test]
fn insert_contains_and_inclusive_expiry_update_accounting() {
    let mut cache = NegativeResolutionCache::new();
    let k1 = digest(1);
    let k2 = digest(2);

    cache.insert(k1, 1_000, 60);
    cache.insert(k2, 1_000, 120);
    assert!(!cache.is_empty());
    assert_eq!(cache.entry_count(), 2);
    assert_eq!(
        cache.payload_bytes() + cache.remaining_budget_bytes(),
        cache.budget_bytes()
    );
    assert!(cache.payload_bytes() > 0);

    // Just before expiry: both are live.
    assert!(cache.contains(&k1, 1_059));
    assert!(cache.contains(&k2, 1_059));

    // At exact expiry timestamp (`now >= expires_at`): k1 expires and is removed.
    assert!(!cache.contains(&k1, 1_060));
    assert_eq!(cache.entry_count(), 1);
    assert!(cache.contains(&k2, 1_119));
    assert!(!cache.contains(&k2, 1_120));
    assert!(cache.is_empty());
    assert_eq!(cache.payload_bytes(), 0);
}

#[test]
fn zero_ttl_evicts_existing_key_and_does_not_retain_new_key() {
    let mut cache = NegativeResolutionCache::new();
    let existing = digest(7);
    let transient = digest(8);

    cache.insert(existing, 500, 30);
    assert_eq!(cache.entry_count(), 1);

    // Re-inserting with TTL 0 removes the existing entry.
    cache.insert(existing, 505, 0);
    assert!(!cache.contains(&existing, 505));
    assert_eq!(cache.entry_count(), 0);

    // Inserting a new key with TTL 0 retains nothing.
    cache.insert(transient, 505, 0);
    assert!(!cache.contains(&transient, 505));
    assert!(cache.is_empty());
}

#[test]
fn reinsert_refreshes_ttl_without_duplicating_entry_count() {
    let mut cache = NegativeResolutionCache::new();
    let key = digest(42);

    cache.insert(key, 100, 10);
    let bytes_once = cache.payload_bytes();
    cache.insert(key, 105, 100);
    assert_eq!(cache.entry_count(), 1);
    assert_eq!(cache.payload_bytes(), bytes_once);
    assert!(cache.contains(&key, 200));
    assert!(!cache.contains(&key, 205));
}

#[test]
fn prune_expired_and_clear_reclaim_budget_headroom() {
    let mut cache = NegativeResolutionCache::new();
    cache.insert(digest(10), 100, 10);
    cache.insert(digest(11), 100, 20);
    cache.insert(digest(12), 100, 50);
    assert_eq!(cache.entry_count(), 3);

    // At now = 120, entries expiring at 110 and 120 are pruned; 150 remains.
    let removed = cache.prune_expired(120);
    assert_eq!(removed, 2);
    assert_eq!(cache.entry_count(), 1);
    assert!(cache.contains(&digest(12), 120));

    // Pruning again at the same timestamp removes nothing.
    assert_eq!(cache.prune_expired(120), 0);

    // Clear resets all accounting to empty.
    cache.clear();
    assert!(cache.is_empty());
    assert_eq!(cache.payload_bytes(), 0);
    assert_eq!(cache.remaining_budget_bytes(), cache.budget_bytes());
}
