//! Property-based tests for `id_sync::receive_budget` and
//! `id_sync::negative_cache`.
//!
//! Covers `ReceiveBudget` atomic admission, object-before-byte precedence,
//! saturating `replenish`, `ReceiveHeadroomMetrics` counter conservation,
//! and `NegativeResolutionCache` TTL boundaries, zero-TTL removal, budget
//! accounting, and `prune_expired` invariance.

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
use proptest::prelude::*;

fn make_key(id: u64) -> [u8; 32] {
    let mut key = [0u8; 32];
    key[..8].copy_from_slice(&id.to_be_bytes());
    key
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn receive_budget_check_can_accept_and_accept_agree_with_atomic_rollback(
        max_objects in 0u64..=100,
        max_bytes in 0u64..=10_000,
        units in prop::collection::vec((0u64..=30, 0u64..=3_000), 1..=25),
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let mut metrics = ReceiveHeadroomMetrics::new();
        let mut spent_objects = 0u64;
        let mut spent_bytes = 0u64;
        let mut expected_obj_pauses = 0u64;
        let mut expected_byte_pauses = 0u64;

        for (objs, bytes) in units {
            let before = budget;
            let preflight = budget.check(objs, bytes);
            let can = budget.can_accept(objs, bytes);
            prop_assert_eq!(can, preflight.is_ok());
            prop_assert_eq!(
                budget.is_exhausted(),
                budget.remaining_objects() == 0 || budget.remaining_bytes() == 0
            );

            let res = budget.accept_recorded(objs, bytes, &mut metrics);
            prop_assert_eq!(res, preflight);

            match res {
                Ok(()) => {
                    spent_objects += objs;
                    spent_bytes += bytes;
                    prop_assert_eq!(budget.remaining_objects(), max_objects - spent_objects);
                    prop_assert_eq!(budget.remaining_bytes(), max_bytes - spent_bytes);
                }
                Err(pause) => {
                    prop_assert_eq!(budget, before);
                    if objs > before.remaining_objects() {
                        prop_assert_eq!(pause, ReceivePause::ObjectLimit);
                        prop_assert_eq!(pause.code(), "object_limit");
                        expected_obj_pauses += 1;
                    } else {
                        prop_assert_eq!(pause, ReceivePause::ByteLimit);
                        prop_assert_eq!(pause.code(), "byte_limit");
                        expected_byte_pauses += 1;
                    }
                }
            }
        }

        let snap = metrics.snapshot();
        prop_assert_eq!(snap.receive_pause_count(ReceivePause::ObjectLimit), expected_obj_pauses);
        prop_assert_eq!(snap.receive_pause_count(ReceivePause::ByteLimit), expected_byte_pauses);
        prop_assert_eq!(snap.total_pauses(), expected_obj_pauses + expected_byte_pauses);
        prop_assert_eq!(snap.total_freshness_refusals(), 0);
        prop_assert_eq!(snap.total_events(), snap.total_pauses());
        prop_assert_eq!(snap.has_recorded_events(), snap.total_events() > 0);
        prop_assert_eq!(snap.has_refusals(), snap.has_recorded_events());

        metrics.reset();
        prop_assert_eq!(metrics.total_events(), 0);
        prop_assert!(!metrics.has_recorded_events());
    }

    #[test]
    fn receive_budget_replenish_saturates_without_wraparound(
        init_objs in any::<u64>(),
        init_bytes in any::<u64>(),
        add_objs in any::<u64>(),
        add_bytes in any::<u64>(),
    ) {
        let mut budget = ReceiveBudget::new(init_objs, init_bytes);
        budget.replenish(add_objs, add_bytes);
        prop_assert_eq!(budget.remaining_objects(), init_objs.saturating_add(add_objs));
        prop_assert_eq!(budget.remaining_bytes(), init_bytes.saturating_add(add_bytes));
    }

    #[test]
    fn negative_cache_enforces_strict_expiry_and_zero_ttl_removal(
        key_id in any::<u64>(),
        insert_now in 0u64..=(u64::MAX - 10_000),
        ttl in 1u64..=5_000,
    ) {
        let mut cache = NegativeResolutionCache::new();
        let key = make_key(key_id);
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
        prop_assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);

        cache.insert(key, insert_now, ttl);
        prop_assert_eq!(cache.entry_count(), 1);
        prop_assert!(!cache.is_empty());
        prop_assert_eq!(
            cache.payload_bytes().saturating_add(cache.remaining_budget_bytes()),
            cache.budget_bytes()
        );

        let last_live = insert_now.saturating_add(ttl).saturating_sub(1);
        prop_assert!(cache.contains(&key, last_live));

        let expiry = insert_now.saturating_add(ttl);
        prop_assert!(!cache.contains(&key, expiry));
        prop_assert_eq!(cache.entry_count(), 0);

        // Zero-TTL insert removes an existing live entry instead of retaining it.
        cache.insert(key, insert_now, ttl);
        prop_assert_eq!(cache.entry_count(), 1);
        cache.insert(key, insert_now, 0);
        prop_assert!(!cache.contains(&key, insert_now));
        prop_assert_eq!(cache.entry_count(), 0);
    }

    #[test]
    fn negative_cache_prune_expired_matches_live_set_and_clear_empties(
        entries in prop::collection::vec((0u64..=32, 0u64..=100, 1u64..=100), 1..=30),
        prune_now in 0u64..=250,
    ) {
        let mut cache = NegativeResolutionCache::new();
        let mut expected_expiry = std::collections::BTreeMap::new();

        for (id, now, ttl) in entries {
            cache.insert(make_key(id), now, ttl);
            expected_expiry.insert(id, now.saturating_add(ttl));
        }

        let before_count = cache.entry_count();
        prop_assert_eq!(before_count, expected_expiry.len());

        let expected_expired = expected_expiry
            .values()
            .filter(|&&exp| prune_now >= exp)
            .count();
        let removed = cache.prune_expired(prune_now);
        prop_assert_eq!(removed, expected_expired);
        prop_assert_eq!(cache.entry_count(), before_count - expected_expired);
        prop_assert_eq!(
            cache.payload_bytes().saturating_add(cache.remaining_budget_bytes()),
            cache.budget_bytes()
        );

        for (id, exp) in expected_expiry {
            let live = prune_now < exp;
            prop_assert_eq!(cache.contains(&make_key(id), prune_now), live);
        }

        cache.clear();
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 0);
        prop_assert_eq!(cache.payload_bytes(), 0);
    }

    #[test]
    fn negative_cache_handles_u64_max_timestamp_saturation(
        key_id in any::<u64>(),
        ttl in 1u64..=1_000,
    ) {
        let mut cache = NegativeResolutionCache::new();
        let key = make_key(key_id);
        cache.insert(key, u64::MAX - 1, ttl);
        // expires_at saturates at u64::MAX: live at u64::MAX - 1, expired at u64::MAX.
        prop_assert!(cache.contains(&key, u64::MAX - 1));
        prop_assert!(!cache.contains(&key, u64::MAX));
        prop_assert!(cache.is_empty());
    }
}
