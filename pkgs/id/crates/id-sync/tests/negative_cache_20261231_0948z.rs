//! Integration tests for `id_sync::negative_cache` bounded LRU and expiry invariants.
//!
//! Refs #22006.

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};

fn digest(id: u64) -> [u8; 32] {
    let mut key = [0_u8; 32];
    key[..8].copy_from_slice(&id.to_be_bytes());
    key[24..].copy_from_slice(&id.to_le_bytes());
    key
}

#[test]
fn default_and_new_start_empty_with_sixteen_mib_budget() {
    let from_new = NegativeResolutionCache::new();
    let from_default = NegativeResolutionCache::default();

    for cache in [&from_new, &from_default] {
        assert!(cache.is_empty());
        assert_eq!(cache.entry_count(), 0);
        assert_eq!(cache.payload_bytes(), 0);
        assert_eq!(cache.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
        assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
        assert!(format!("{cache:?}").contains("NegativeResolutionCache"));
    }
}

#[test]
fn insert_contains_and_ttl_expiry_boundaries() {
    let mut cache = NegativeResolutionCache::new();
    let k1 = digest(1);

    assert!(!cache.contains(&k1, 100));
    cache.insert(k1, 100, 30);

    assert!(!cache.is_empty());
    assert_eq!(cache.entry_count(), 1);
    let single_entry_bytes = cache.payload_bytes();
    assert!(single_entry_bytes > 0);
    assert_eq!(
        cache.remaining_budget_bytes(),
        cache.budget_bytes() - single_entry_bytes
    );

    assert!(cache.contains(&k1, 100));
    assert!(cache.contains(&k1, 129));
    // Expiry is exclusive: now >= expires_at evicts the entry.
    assert!(!cache.contains(&k1, 130));
    assert!(cache.is_empty());
    assert_eq!(cache.entry_count(), 0);
    assert_eq!(cache.payload_bytes(), 0);
    assert_eq!(cache.remaining_budget_bytes(), cache.budget_bytes());

    // Saturating addition near u64::MAX must not wrap around.
    let k2 = digest(2);
    cache.insert(k2, u64::MAX - 5, 100);
    assert!(cache.contains(&k2, u64::MAX - 1));
    assert!(!cache.contains(&k2, u64::MAX));
    assert!(cache.is_empty());
}

#[test]
fn zero_ttl_evicts_existing_key_and_does_not_retain_new_key() {
    let mut cache = NegativeResolutionCache::new();
    let existing = digest(10);
    let fresh = digest(11);

    cache.insert(existing, 50, 60);
    assert!(cache.contains(&existing, 55));
    assert_eq!(cache.entry_count(), 1);

    cache.insert(existing, 55, 0);
    assert!(!cache.contains(&existing, 55));
    assert!(cache.is_empty());

    cache.insert(fresh, 55, 0);
    assert!(!cache.contains(&fresh, 55));
    assert_eq!(cache.entry_count(), 0);
    assert_eq!(cache.payload_bytes(), 0);
}

#[test]
fn reinsert_updates_ttl_without_double_charging_budget() {
    let mut cache = NegativeResolutionCache::new();
    let k = digest(42);

    cache.insert(k, 10, 20);
    let bytes_after_first = cache.payload_bytes();
    assert_eq!(cache.entry_count(), 1);

    // Extend expiry via re-insert: count and bytes must remain identical.
    cache.insert(k, 25, 50);
    assert_eq!(cache.entry_count(), 1);
    assert_eq!(cache.payload_bytes(), bytes_after_first);
    assert!(cache.contains(&k, 74));
    assert!(!cache.contains(&k, 75));

    // Shorten expiry via re-insert.
    cache.insert(k, 100, 100);
    cache.insert(k, 100, 5);
    assert_eq!(cache.entry_count(), 1);
    assert_eq!(cache.payload_bytes(), bytes_after_first);
    assert!(cache.contains(&k, 104));
    assert!(!cache.contains(&k, 105));
}

#[test]
fn prune_expired_removes_only_expired_entries_and_reclaims_budget() {
    let mut cache = NegativeResolutionCache::new();
    let k_short = digest(1);
    let k_mid = digest(2);
    let k_long = digest(3);

    cache.insert(k_short, 10, 10); // expires at 20
    cache.insert(k_mid, 10, 25); // expires at 35
    cache.insert(k_long, 10, 60); // expires at 70

    let per_entry = cache.payload_bytes() / 3;
    assert_eq!(cache.entry_count(), 3);
    assert_eq!(cache.prune_expired(19), 0);
    assert_eq!(cache.entry_count(), 3);

    assert_eq!(cache.prune_expired(20), 1);
    assert_eq!(cache.entry_count(), 2);
    assert_eq!(cache.payload_bytes(), 2 * per_entry);
    assert!(!cache.contains(&k_short, 20));
    assert!(cache.contains(&k_mid, 20));
    assert!(cache.contains(&k_long, 20));

    assert_eq!(cache.prune_expired(35), 1);
    assert_eq!(cache.entry_count(), 1);
    assert_eq!(cache.payload_bytes(), per_entry);
    assert!(!cache.contains(&k_mid, 35));
    assert!(cache.contains(&k_long, 35));

    cache.clear();
    assert!(cache.is_empty());
    assert_eq!(cache.entry_count(), 0);
    assert_eq!(cache.payload_bytes(), 0);
    assert_eq!(cache.remaining_budget_bytes(), cache.budget_bytes());
}

#[test]
fn accounting_invariant_holds_across_batch_churn() {
    let mut cache = NegativeResolutionCache::new();
    for i in 0..128_u64 {
        cache.insert(digest(i), 1_000, 10 + (i % 5) * 10);
        assert!(cache.payload_bytes() <= MAX_NEGATIVE_CACHE_BYTES);
        assert_eq!(
            cache.payload_bytes() + cache.remaining_budget_bytes(),
            cache.budget_bytes()
        );
    }
    assert_eq!(cache.entry_count(), 128);

    // Touch every even key to exercise LRU stamp refreshes.
    for i in (0..128_u64).step_by(2) {
        assert!(cache.contains(&digest(i), 1_005));
    }

    // Prune the earliest expiry bucket (expires at 1_010: i % 5 == 0).
    let expected_expired = (0..128_u64).filter(|i| i % 5 == 0).count();
    assert_eq!(cache.prune_expired(1_010), expected_expired);
    assert_eq!(cache.entry_count(), 128 - expected_expired);
    assert_eq!(
        cache.payload_bytes() + cache.remaining_budget_bytes(),
        cache.budget_bytes()
    );
}
