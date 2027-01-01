//! Integration tests for `id_sync::negative_cache` (Refs #22006).

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};

fn digest_key(id: u64) -> [u8; 32] {
    let mut key = [0u8; 32];
    key[..8].copy_from_slice(&id.to_be_bytes());
    key[24..].copy_from_slice(&(!id).to_le_bytes());
    key
}

#[test]
fn default_budget_lifecycle_expiry_and_zero_ttl_eviction() {
    let mut cache = NegativeResolutionCache::default();
    assert!(cache.is_empty());
    assert_eq!(cache.entry_count(), 0);
    assert_eq!(cache.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
    assert_eq!(cache.payload_bytes(), 0);
    assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);

    let key = digest_key(1);
    assert!(!cache.contains(&key, 100));

    cache.insert(key, 100, 30);
    assert!(!cache.is_empty());
    assert_eq!(cache.entry_count(), 1);
    let single_entry_bytes = cache.payload_bytes();
    assert!(single_entry_bytes > 0);
    assert_eq!(
        cache.remaining_budget_bytes(),
        MAX_NEGATIVE_CACHE_BYTES - single_entry_bytes
    );

    assert!(cache.contains(&key, 129));
    assert!(!cache.contains(&key, 130));
    assert!(cache.is_empty());
    assert_eq!(cache.payload_bytes(), 0);

    cache.insert(key, 200, 60);
    assert!(cache.contains(&key, 205));
    cache.insert(key, 206, 0);
    assert!(!cache.contains(&key, 206));
    assert!(cache.is_empty());
}

#[test]
fn reinsert_updates_expiry_without_double_accounting() {
    let mut cache = NegativeResolutionCache::new();
    let key = digest_key(42);

    cache.insert(key, 10, 5);
    let first_bytes = cache.payload_bytes();
    assert_eq!(cache.entry_count(), 1);

    cache.insert(key, 12, 50);
    assert_eq!(cache.entry_count(), 1);
    assert_eq!(cache.payload_bytes(), first_bytes);
    assert!(cache.contains(&key, 61));
    assert!(!cache.contains(&key, 62));
    assert!(cache.is_empty());
}

#[test]
fn saturating_ttl_overflow_prune_expired_and_clear() {
    let mut cache = NegativeResolutionCache::new();
    let saturated = digest_key(7);
    let short_a = digest_key(8);
    let short_b = digest_key(9);

    cache.insert(saturated, u64::MAX - 5, 100);
    cache.insert(short_a, 100, 10);
    cache.insert(short_b, 100, 25);
    assert_eq!(cache.entry_count(), 3);

    assert_eq!(cache.prune_expired(109), 0);
    assert_eq!(cache.prune_expired(110), 1);
    assert_eq!(cache.entry_count(), 2);
    assert!(!cache.contains(&short_a, 110));
    assert!(cache.contains(&short_b, 110));
    assert!(cache.contains(&saturated, u64::MAX - 1));
    assert!(!cache.contains(&saturated, u64::MAX));
    assert_eq!(cache.entry_count(), 1);

    cache.clear();
    assert!(cache.is_empty());
    assert_eq!(cache.entry_count(), 0);
    assert_eq!(cache.payload_bytes(), 0);
    assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
}

#[test]
fn batch_insert_and_midpoint_prune_preserve_budget_invariants() {
    let mut cache = NegativeResolutionCache::new();
    for idx in 0..256u64 {
        let ttl = if idx < 128 { 20 } else { 100 };
        cache.insert(digest_key(idx), 1_000, ttl);
    }

    assert_eq!(cache.entry_count(), 256);
    assert_eq!(
        cache.payload_bytes() + cache.remaining_budget_bytes(),
        cache.budget_bytes()
    );
    assert!(cache.payload_bytes() <= MAX_NEGATIVE_CACHE_BYTES);

    let removed = cache.prune_expired(1_020);
    assert_eq!(removed, 128);
    assert_eq!(cache.entry_count(), 128);
    assert_eq!(
        cache.payload_bytes() + cache.remaining_budget_bytes(),
        cache.budget_bytes()
    );

    assert!(!cache.contains(&digest_key(0), 1_020));
    assert!(!cache.contains(&digest_key(127), 1_020));
    assert!(cache.contains(&digest_key(128), 1_020));
    assert!(cache.contains(&digest_key(255), 1_020));
}
