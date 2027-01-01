//! Integration tests for `id_sync::negative_cache` bounded LRU negative
//! namespace-resolution cache under TTL boundaries, zero-TTL removal,
//! batch pruning, and 16 MiB budget accounting (Refs #22006, #4406).

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};

fn digest_key(seed: u64) -> [u8; 32] {
    let mut key = [0_u8; 32];
    key[..8].copy_from_slice(&seed.to_be_bytes());
    key[24..].copy_from_slice(&seed.to_le_bytes());
    key
}

#[test]
fn cache_defaults_to_16_mib_and_tracks_live_ttl_boundaries() {
    let mut cache = NegativeResolutionCache::default();
    assert!(cache.is_empty());
    assert_eq!(cache.entry_count(), 0);
    assert_eq!(cache.payload_bytes(), 0);
    assert_eq!(cache.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
    assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);

    let key = digest_key(42);
    cache.insert(key, 1_000, 30);
    assert!(!cache.is_empty());
    assert_eq!(cache.entry_count(), 1);
    assert!(cache.payload_bytes() > 0);
    assert_eq!(
        cache.payload_bytes() + cache.remaining_budget_bytes(),
        cache.budget_bytes()
    );

    // Strictly before expires_at (1030) is a hit; at expires_at is an eviction miss.
    assert!(cache.contains(&key, 1_029));
    assert_eq!(cache.entry_count(), 1);
    assert!(!cache.contains(&key, 1_030));
    assert!(cache.is_empty());
    assert_eq!(cache.payload_bytes(), 0);
}

#[test]
fn zero_ttl_evicts_existing_entry_and_saturating_ttl_never_wraps() {
    let mut cache = NegativeResolutionCache::new();
    let short_key = digest_key(7);
    let max_key = digest_key(8);

    cache.insert(short_key, 100, 60);
    assert!(cache.contains(&short_key, 110));

    // Re-inserting with TTL 0 removes the previously retained entry immediately.
    cache.insert(short_key, 111, 0);
    assert!(!cache.contains(&short_key, 111));
    assert_eq!(cache.entry_count(), 0);

    // Near-u64::MAX expiry saturates rather than wrapping around to an immediate miss.
    cache.insert(max_key, u64::MAX - 5, 100);
    assert!(cache.contains(&max_key, u64::MAX - 1));
    assert!(!cache.contains(&max_key, u64::MAX));
}

#[test]
fn prune_expired_and_clear_reclaim_budget_headroom() {
    let mut cache = NegativeResolutionCache::new();
    for id in 0_u64..10 {
        cache.insert(digest_key(id), 1_000, 10);
    }
    for id in 10_u64..25 {
        cache.insert(digest_key(id), 1_000, 60);
    }
    assert_eq!(cache.entry_count(), 25);
    let bytes_before_prune = cache.payload_bytes();

    // At t=1010, the first 10 entries expire while the remaining 15 stay live.
    let removed = cache.prune_expired(1_010);
    assert_eq!(removed, 10);
    assert_eq!(cache.entry_count(), 15);
    assert!(cache.payload_bytes() < bytes_before_prune);
    assert_eq!(cache.prune_expired(1_010), 0);

    for id in 0_u64..10 {
        assert!(!cache.contains(&digest_key(id), 1_010));
    }
    for id in 10_u64..25 {
        assert!(cache.contains(&digest_key(id), 1_010));
    }

    cache.clear();
    assert!(cache.is_empty());
    assert_eq!(cache.entry_count(), 0);
    assert_eq!(cache.payload_bytes(), 0);
    assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
}
