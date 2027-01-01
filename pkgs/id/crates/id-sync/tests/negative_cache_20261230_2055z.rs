//! Cloud-scale and edge-case integration tests for `id_sync::negative_cache`.
//!
//! Covers `Default` parity, duplicate-key TTL extension/shortening without
//! budget inflation, saturating `u64::MAX` expiry arithmetic, staggered
//! multi-cohort `prune_expired` budget conservation, and high-churn lookup
//! and overwrite accounting invariants.
//!
//! Refs #22006.

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};

fn key_for(id: u64) -> [u8; 32] {
    let mut out = [0u8; 32];
    out[..8].copy_from_slice(&id.to_be_bytes());
    out[24..].copy_from_slice(&id.to_le_bytes());
    out
}

#[test]
fn default_matches_new_and_debug_format() {
    let mut from_new = NegativeResolutionCache::new();
    let mut from_default = NegativeResolutionCache::default();

    assert!(from_new.is_empty());
    assert!(from_default.is_empty());
    assert_eq!(from_new.entry_count(), 0);
    assert_eq!(from_default.entry_count(), 0);
    assert_eq!(from_new.payload_bytes(), 0);
    assert_eq!(from_default.payload_bytes(), 0);
    assert_eq!(from_new.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
    assert_eq!(from_default.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
    assert_eq!(from_new.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
    assert_eq!(
        from_default.remaining_budget_bytes(),
        MAX_NEGATIVE_CACHE_BYTES
    );
    assert!(!from_new.contains(&key_for(7), 0));
    assert!(!from_default.contains(&key_for(7), 0));
    assert!(format!("{from_default:?}").contains("NegativeResolutionCache"));
}

#[test]
fn reinsert_same_key_updates_ttl_without_inflating_budget() {
    let mut cache = NegativeResolutionCache::new();
    let key = key_for(42);

    cache.insert(key, 1_000, 30);
    let single_entry_bytes = cache.payload_bytes();
    assert!(single_entry_bytes > 0);
    assert_eq!(cache.entry_count(), 1);
    assert_eq!(
        cache.remaining_budget_bytes(),
        MAX_NEGATIVE_CACHE_BYTES - single_entry_bytes
    );

    // Extending TTL for the same key must keep entry_count and payload_bytes flat.
    cache.insert(key, 1_010, 90);
    assert_eq!(cache.entry_count(), 1);
    assert_eq!(cache.payload_bytes(), single_entry_bytes);
    assert!(cache.contains(&key, 1_050));
    assert!(cache.contains(&key, 1_099));

    // Shortening TTL for the same key takes effect immediately.
    cache.insert(key, 1_050, 5);
    assert_eq!(cache.entry_count(), 1);
    assert_eq!(cache.payload_bytes(), single_entry_bytes);
    assert!(cache.contains(&key, 1_054));
    assert!(!cache.contains(&key, 1_055));
    assert!(cache.is_empty());
    assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);

    // Zero-TTL re-insert removes a live entry and reclaims all accounted bytes.
    cache.insert(key, 2_000, 120);
    assert_eq!(cache.entry_count(), 1);
    cache.insert(key, 2_010, 0);
    assert!(cache.is_empty());
    assert_eq!(cache.entry_count(), 0);
    assert_eq!(cache.payload_bytes(), 0);
    assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
    assert!(!cache.contains(&key, 2_010));
}

#[test]
fn saturating_expiry_at_u64_max_never_wraps() {
    let mut cache = NegativeResolutionCache::new();
    let near_max = key_for(99);

    cache.insert(near_max, u64::MAX - 5, 100);
    assert_eq!(cache.entry_count(), 1);
    assert!(cache.contains(&near_max, u64::MAX - 1));
    assert_eq!(cache.prune_expired(u64::MAX - 1), 0);
    assert_eq!(cache.entry_count(), 1);

    // At exact saturated expiry (u64::MAX), entry is expired and pruned cleanly.
    assert_eq!(cache.prune_expired(u64::MAX), 1);
    assert!(cache.is_empty());
    assert_eq!(cache.payload_bytes(), 0);
    assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
}

#[test]
fn batch_prune_expired_conserves_budget_across_staggered_cohorts() {
    let mut cache = NegativeResolutionCache::new();
    let base_now = 10_000u64;

    // 4 cohorts of 64 keys expiring at base_now + {10, 20, 30, 40}.
    for cohort in 0u64..4 {
        let ttl = (cohort + 1) * 10;
        for idx in 0u64..64 {
            cache.insert(key_for(cohort * 1_000 + idx), base_now, ttl);
        }
    }

    assert_eq!(cache.entry_count(), 256);
    assert_eq!(
        cache.payload_bytes() + cache.remaining_budget_bytes(),
        cache.budget_bytes()
    );

    // Before first cohort expires, nothing is pruned.
    assert_eq!(cache.prune_expired(base_now + 9), 0);
    assert_eq!(cache.entry_count(), 256);

    // Expire cohort 0 at exact boundary base_now + 10.
    assert_eq!(cache.prune_expired(base_now + 10), 64);
    assert_eq!(cache.entry_count(), 192);
    assert_eq!(
        cache.payload_bytes() + cache.remaining_budget_bytes(),
        cache.budget_bytes()
    );

    // Lazy eviction via contains() on a cohort-1 key at base_now + 20.
    assert!(!cache.contains(&key_for(1_000), base_now + 20));
    assert_eq!(cache.entry_count(), 191);
    // Remaining 63 keys of cohort 1 are evicted by prune_expired.
    assert_eq!(cache.prune_expired(base_now + 20), 63);
    assert_eq!(cache.entry_count(), 128);

    // Cohort 2 and 3 still live at base_now + 25.
    assert!(cache.contains(&key_for(2_005), base_now + 25));
    assert!(cache.contains(&key_for(3_063), base_now + 25));

    // Clear reclaims everything and allows clean reuse.
    cache.clear();
    assert!(cache.is_empty());
    assert_eq!(cache.entry_count(), 0);
    assert_eq!(cache.payload_bytes(), 0);
    assert_eq!(cache.remaining_budget_bytes(), cache.budget_bytes());

    cache.insert(key_for(5_000), base_now + 50, 15);
    assert_eq!(cache.entry_count(), 1);
    assert!(cache.contains(&key_for(5_000), base_now + 64));
    assert!(!cache.contains(&key_for(5_000), base_now + 65));
}

#[test]
fn thundering_herd_churn_keeps_accounting_consistent() {
    let mut cache = NegativeResolutionCache::new();
    let base_now = 50_000u64;

    for i in 0u64..500 {
        cache.insert(key_for(i), base_now, 60);
    }
    let bytes_for_500 = cache.payload_bytes();
    assert_eq!(cache.entry_count(), 500);
    assert!(bytes_for_500 <= cache.budget_bytes());
    assert_eq!(bytes_for_500 % 500, 0);

    // Interleaved hot-key hits and TTL refreshes must preserve exact counts.
    for round in 0u64..10 {
        let now = base_now + round;
        for hot in 0u64..25 {
            assert!(cache.contains(&key_for(hot), now));
        }
        cache.insert(key_for(round), now, 120);
    }

    assert_eq!(cache.entry_count(), 500);
    assert_eq!(cache.payload_bytes(), bytes_for_500);
    assert_eq!(
        cache.payload_bytes() + cache.remaining_budget_bytes(),
        cache.budget_bytes()
    );
}
