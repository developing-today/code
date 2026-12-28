//! Integration tests for `id_sync::negative_cache` (`NegativeResolutionCache`).
//!
//! Covers default budget invariants, saturating expiry arithmetic, re-insertion
//! accounting stability, zero-TTL removal, idempotent pruning, and clear recovery.

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};

fn digest(id: u64) -> [u8; 32] {
    let mut key = [0_u8; 32];
    key[..8].copy_from_slice(&id.to_be_bytes());
    key
}

#[test]
fn default_and_new_start_empty_with_full_16_mib_budget() {
    let from_new = NegativeResolutionCache::new();
    let from_default = NegativeResolutionCache::default();

    for cache in [&from_new, &from_default] {
        assert!(cache.is_empty());
        assert_eq!(cache.entry_count(), 0);
        assert_eq!(cache.payload_bytes(), 0);
        assert_eq!(cache.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
        assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
    }
}

#[test]
fn reinserting_existing_key_updates_expiry_without_inflating_budget() {
    let mut cache = NegativeResolutionCache::new();
    let key = digest(42);

    cache.insert(key, 100, 10);
    let single_entry_bytes = cache.payload_bytes();
    assert!(single_entry_bytes > 0);
    assert_eq!(cache.entry_count(), 1);
    assert_eq!(
        cache.remaining_budget_bytes(),
        cache.budget_bytes() - single_entry_bytes
    );

    // Re-inserting the same key extends its TTL without double-charging bytes.
    cache.insert(key, 105, 50);
    assert_eq!(cache.entry_count(), 1);
    assert_eq!(cache.payload_bytes(), single_entry_bytes);
    assert!(cache.contains(&key, 154));
    assert!(!cache.contains(&key, 155));
    assert!(cache.is_empty());
    assert_eq!(cache.payload_bytes(), 0);
}

#[test]
fn zero_ttl_evicts_existing_entry_and_reclaims_budget() {
    let mut cache = NegativeResolutionCache::new();
    let k1 = digest(1);
    let k2 = digest(2);

    cache.insert(k1, 10, 60);
    cache.insert(k2, 10, 60);
    let two_entry_bytes = cache.payload_bytes();
    assert_eq!(cache.entry_count(), 2);

    // Zero TTL on an already-cached key deletes it and returns its headroom.
    cache.insert(k1, 15, 0);
    assert_eq!(cache.entry_count(), 1);
    assert_eq!(cache.payload_bytes() * 2, two_entry_bytes);
    assert!(!cache.contains(&k1, 15));
    assert!(cache.contains(&k2, 15));

    // Zero TTL on an unseen key is a clean no-op.
    cache.insert(digest(99), 15, 0);
    assert_eq!(cache.entry_count(), 1);
}

#[test]
fn saturating_expiry_near_u64_max_does_not_wrap() {
    let mut cache = NegativeResolutionCache::new();
    let key = digest(7);

    cache.insert(key, u64::MAX - 5, 100);
    assert!(cache.contains(&key, u64::MAX - 1));
    // At exact saturating ceiling (`now >= expires_at`), entry expires cleanly.
    assert!(!cache.contains(&key, u64::MAX));
    assert!(cache.is_empty());
}

#[test]
fn prune_expired_is_exact_and_idempotent_and_clear_resets_cache() {
    let mut cache = NegativeResolutionCache::new();
    cache.insert(digest(1), 10, 5);  // expires at 15
    cache.insert(digest(2), 10, 10); // expires at 20
    cache.insert(digest(3), 10, 20); // expires at 30

    assert_eq!(cache.prune_expired(14), 0);
    assert_eq!(cache.entry_count(), 3);

    // At t = 20, both t=15 and t=20 entries expire; t=30 stays live.
    assert_eq!(cache.prune_expired(20), 2);
    assert_eq!(cache.entry_count(), 1);
    assert_eq!(cache.prune_expired(20), 0);
    assert!(!cache.contains(&digest(1), 20));
    assert!(!cache.contains(&digest(2), 20));
    assert!(cache.contains(&digest(3), 20));

    cache.clear();
    assert!(cache.is_empty());
    assert_eq!(cache.entry_count(), 0);
    assert_eq!(cache.payload_bytes(), 0);
    assert_eq!(cache.remaining_budget_bytes(), cache.budget_bytes());

    // Cache remains usable after clear.
    cache.insert(digest(10), 100, 30);
    assert_eq!(cache.entry_count(), 1);
    assert!(cache.contains(&digest(10), 129));
}
