//! Property-based invariants for [`id_sync::negative_cache`] and
//! [`id_sync::receive_budget`] (`#22006`, `#5800`, `#4406`, `#20785`).
//!
//! Covers:
//! - `NegativeResolutionCache` TTL expiry boundaries, zero-TTL removal,
//!   re-insertion idempotence on byte accounting, and `MAX_NEGATIVE_CACHE_BYTES` ceiling.
//! - `ReceiveBudget` exact-fit acceptance, atomic fail-closed rejection,
//!   object-before-byte precedence, and conservation of allowance across sequences.
//! - `ReceiveHeadroomMetrics` pause recording, total pause conservation, and snapshots.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn negative_cache_ttl_expiry_zero_ttl_and_budget_invariants(
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
        now in 0u64..=(u64::MAX - 10_000_000),
        ttl in 1u64..=1_000_000u64,
    ) {
        let mut cache = NegativeResolutionCache::new();
        prop_assert_eq!(cache.payload_bytes(), 0);
        prop_assert!(!cache.contains(&key_a, now));

        cache.insert(key_a, now, ttl);
        let bytes_one = cache.payload_bytes();
        prop_assert!(bytes_one > 0);
        prop_assert!(bytes_one <= MAX_NEGATIVE_CACHE_BYTES);

        // Live before expiry boundary.
        let expires_at = now.saturating_add(ttl);
        prop_assert!(cache.contains(&key_a, now));
        prop_assert!(cache.contains(&key_a, expires_at.saturating_sub(1)));

        // Re-inserting the same key does not inflate accounted payload bytes.
        cache.insert(key_a, now, ttl.saturating_add(10));
        prop_assert_eq!(cache.payload_bytes(), bytes_one);

        // Inserting a second distinct key grows payload bytes by exactly one entry.
        if key_b != key_a {
            cache.insert(key_b, now, ttl);
            prop_assert_eq!(cache.payload_bytes(), bytes_one.saturating_mul(2));
        }

        // Zero-TTL insert removes the entry and never retains it.
        cache.insert(key_a, now, 0);
        prop_assert!(!cache.contains(&key_a, now));

        // Exact expiry boundary evicts key_b when present.
        if key_b != key_a {
            prop_assert!(!cache.contains(&key_b, expires_at));
        }
        prop_assert_eq!(cache.payload_bytes(), 0);
    }

    #[test]
    fn receive_budget_exact_fit_atomic_rejection_and_precedence(
        max_objects in 1u64..=1_000u64,
        max_bytes in 1u64..=1_000_000u64,
        extra_objects in 1u64..=100u64,
        extra_bytes in 1u64..=10_000u64,
    ) {
        // Object limit takes precedence when both object and byte caps are exceeded,
        // and the budget remains completely unchanged on refusal.
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let both_over = budget.accept(
            max_objects.saturating_add(extra_objects),
            max_bytes.saturating_add(extra_bytes),
        );
        prop_assert_eq!(both_over, Err(ReceivePause::ObjectLimit));
        prop_assert_eq!(budget.remaining_objects(), max_objects);
        prop_assert_eq!(budget.remaining_bytes(), max_bytes);
        prop_assert!(!budget.is_exhausted());

        // Byte limit refusal leaves both remaining_objects and remaining_bytes intact.
        let byte_over = budget.accept(max_objects, max_bytes.saturating_add(extra_bytes));
        prop_assert_eq!(byte_over, Err(ReceivePause::ByteLimit));
        prop_assert_eq!(budget.remaining_objects(), max_objects);
        prop_assert_eq!(budget.remaining_bytes(), max_bytes);

        // Exact fit is accepted and exhausts the budget.
        prop_assert_eq!(budget.accept(max_objects, max_bytes), Ok(()));
        prop_assert_eq!(budget.remaining_objects(), 0);
        prop_assert_eq!(budget.remaining_bytes(), 0);
        prop_assert!(budget.is_exhausted());
    }

    #[test]
    fn receive_budget_sequence_conservation_and_metrics_accounting(
        init_objects in 0u64..=200u64,
        init_bytes in 0u64..=20_000u64,
        ops in prop::collection::vec((0u64..=50u64, 0u64..=5_000u64), 1..=32),
    ) {
        let mut budget = ReceiveBudget::new(init_objects, init_bytes);
        let mut metrics = ReceiveHeadroomMetrics::new();

        let mut accepted_objects = 0u64;
        let mut accepted_bytes = 0u64;
        let mut expected_obj_pauses = 0u64;
        let mut expected_byte_pauses = 0u64;

        for (objs, bytes) in ops {
            let before_obj = budget.remaining_objects();
            let before_bytes = budget.remaining_bytes();

            match budget.accept_recorded(objs, bytes, &mut metrics) {
                Ok(()) => {
                    accepted_objects = accepted_objects.saturating_add(objs);
                    accepted_bytes = accepted_bytes.saturating_add(bytes);
                    prop_assert_eq!(budget.remaining_objects(), before_obj - objs);
                    prop_assert_eq!(budget.remaining_bytes(), before_bytes - bytes);
                }
                Err(ReceivePause::ObjectLimit) => {
                    expected_obj_pauses = expected_obj_pauses.saturating_add(1);
                    prop_assert!(objs > before_obj);
                    prop_assert_eq!(budget.remaining_objects(), before_obj);
                    prop_assert_eq!(budget.remaining_bytes(), before_bytes);
                }
                Err(ReceivePause::ByteLimit) => {
                    expected_byte_pauses = expected_byte_pauses.saturating_add(1);
                    prop_assert!(objs <= before_obj);
                    prop_assert!(bytes > before_bytes);
                    prop_assert_eq!(budget.remaining_objects(), before_obj);
                    prop_assert_eq!(budget.remaining_bytes(), before_bytes);
                }
            }
        }

        // Conservation laws hold across every sequence.
        prop_assert_eq!(
            budget.remaining_objects().saturating_add(accepted_objects),
            init_objects
        );
        prop_assert_eq!(
            budget.remaining_bytes().saturating_add(accepted_bytes),
            init_bytes
        );

        // Metrics counts and snapshot match observed pauses exactly.
        prop_assert_eq!(
            metrics.receive_pause_count(ReceivePause::ObjectLimit),
            expected_obj_pauses
        );
        prop_assert_eq!(
            metrics.receive_pause_count(ReceivePause::ByteLimit),
            expected_byte_pauses
        );
        prop_assert_eq!(
            metrics.total_pauses(),
            expected_obj_pauses.saturating_add(expected_byte_pauses)
        );
        prop_assert_eq!(metrics.snapshot(), metrics);
        prop_assert_ne!(
            ReceivePause::ObjectLimit.code(),
            ReceivePause::ByteLimit.code()
        );
    }
}
