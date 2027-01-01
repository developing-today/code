//! Additive contract tests for `id_sync::negative_cache` (Refs #22006).

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};

fn digest(id: u64) -> [u8; 32] {
    let mut out = [0u8; 32];
    out[..8].copy_from_slice(&id.to_be_bytes());
    out
}

#[test]
fn negative_cache_tracks_ttl_zero_ttl_removal_and_budget_headroom() {
    let mut cache = NegativeResolutionCache::new();
    assert!(cache.is_empty());
    assert_eq!(cache.entry_count(), 0);
    assert_eq!(cache.payload_bytes(), 0);
    assert_eq!(cache.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
    assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);

    let k1 = digest(1);
    let k2 = digest(2);

    // Zero-TTL insert is never retained.
    cache.insert(k1, 100, 0);
    assert!(cache.is_empty());
    assert!(!cache.contains(&k1, 100));

    // Positive-TTL insert is live until now >= expires_at.
    cache.insert(k1, 100, 30);
    cache.insert(k2, 100, 60);
    assert_eq!(cache.entry_count(), 2);
    assert!(!cache.is_empty());
    assert!(cache.payload_bytes() > 0);
    assert_eq!(
        cache.remaining_budget_bytes(),
        cache.budget_bytes() - cache.payload_bytes()
    );

    assert!(cache.contains(&k1, 129));
    // Exact expiry boundary evicts lazily on lookup.
    assert!(!cache.contains(&k1, 130));
    assert_eq!(cache.entry_count(), 1);

    // Re-inserting an existing live key with TTL 0 removes it immediately.
    assert!(cache.contains(&k2, 130));
    cache.insert(k2, 131, 0);
    assert!(!cache.contains(&k2, 131));
    assert!(cache.is_empty());
    assert_eq!(cache.payload_bytes(), 0);
}

#[test]
fn negative_cache_prune_expired_and_clear_reclaim_budget() {
    let mut cache = NegativeResolutionCache::default();
    cache.insert(digest(10), 1_000, 10);
    cache.insert(digest(11), 1_000, 20);
    cache.insert(digest(12), 1_000, 50);
    assert_eq!(cache.entry_count(), 3);

    // At now = 1_020, keys 10 (exp 1_010) and 11 (exp 1_020) are expired.
    assert_eq!(cache.prune_expired(1_020), 2);
    assert_eq!(cache.entry_count(), 1);
    assert!(!cache.contains(&digest(10), 1_020));
    assert!(!cache.contains(&digest(11), 1_020));
    assert!(cache.contains(&digest(12), 1_020));

    // Pruning again at the same timestamp removes nothing.
    assert_eq!(cache.prune_expired(1_020), 0);

    // Clear drops all remaining entries and restores full budget headroom.
    cache.clear();
    assert!(cache.is_empty());
    assert_eq!(cache.entry_count(), 0);
    assert_eq!(cache.payload_bytes(), 0);
    assert_eq!(cache.remaining_budget_bytes(), cache.budget_bytes());
}
