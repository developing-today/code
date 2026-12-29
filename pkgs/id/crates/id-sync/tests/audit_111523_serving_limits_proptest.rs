//! Property-based tests for `id_sync::serving_limits`.
//!
//! Covers `ShareServingLimits::effective` clamping, zero-limit validation,
//! `plan_fetch` exact partition and atomic oversized-object invariants, and
//! `ServingGate` rate, aggregate, concurrency, refusal-isolation, and pruning
//! behavior.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::serving_limits::{
    DEFAULT_MAX_BYTES_PER_FETCH, DEFAULT_MAX_OBJECTS_PER_FETCH, DEFAULT_MAX_REQUESTS_PER_MINUTE,
    FetchCap, LimitsError, OwnerAggregateLimits, RATE_WINDOW_MS, ServingGate, ServingRefusal,
    ShareServingLimits, plan_fetch,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn share_and_owner_limits_clamping_validation_and_json_roundtrip(
        owner_obj in 1u64..=50_000u64,
        owner_bytes in 1u64..=500_000_000u64,
        owner_rpm in 1u32..=500u32,
        ceil_obj in 1u64..=50_000u64,
        ceil_bytes in 1u64..=500_000_000u64,
        ceil_rpm in 1u32..=500u32,
        win_ms in 1u64..=600_000u64,
        conc in 1u32..=64u32
    ) {
        let defaults = ShareServingLimits::v1_defaults();
        prop_assert_eq!(defaults.max_objects_per_fetch, DEFAULT_MAX_OBJECTS_PER_FETCH);
        prop_assert_eq!(defaults.max_bytes_per_fetch, DEFAULT_MAX_BYTES_PER_FETCH);
        prop_assert_eq!(defaults.max_requests_per_minute, DEFAULT_MAX_REQUESTS_PER_MINUTE);
        prop_assert!(defaults.validate().is_ok());

        let tuned = ShareServingLimits {
            max_objects_per_fetch: owner_obj,
            max_bytes_per_fetch: owner_bytes,
            max_requests_per_minute: owner_rpm,
        };
        let ceilings = ShareServingLimits {
            max_objects_per_fetch: ceil_obj,
            max_bytes_per_fetch: ceil_bytes,
            max_requests_per_minute: ceil_rpm,
        };

        let eff = ShareServingLimits::effective(Some(&tuned), &ceilings);
        prop_assert!(eff.max_objects_per_fetch <= ceilings.max_objects_per_fetch);
        prop_assert!(eff.max_bytes_per_fetch <= ceilings.max_bytes_per_fetch);
        prop_assert!(eff.max_requests_per_minute <= ceilings.max_requests_per_minute);
        prop_assert_eq!(eff.max_objects_per_fetch, owner_obj.min(ceil_obj));
        prop_assert_eq!(eff.max_bytes_per_fetch, owner_bytes.min(ceil_bytes));
        prop_assert_eq!(eff.max_requests_per_minute, owner_rpm.min(ceil_rpm));

        let eff_default = ShareServingLimits::effective(None, &ceilings);
        prop_assert!(eff_default.max_objects_per_fetch <= ceilings.max_objects_per_fetch);
        prop_assert!(eff_default.max_bytes_per_fetch <= ceilings.max_bytes_per_fetch);
        prop_assert!(eff_default.max_requests_per_minute <= ceilings.max_requests_per_minute);

        let json = serde_json::to_string(&eff).unwrap();
        let decoded: ShareServingLimits = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(decoded, eff);

        let mut zero_share = eff;
        zero_share.max_objects_per_fetch = 0;
        prop_assert_eq!(zero_share.validate(), Err(LimitsError::Zero("max_objects_per_fetch")));
        zero_share.max_objects_per_fetch = 1;
        zero_share.max_bytes_per_fetch = 0;
        prop_assert_eq!(zero_share.validate(), Err(LimitsError::Zero("max_bytes_per_fetch")));
        zero_share.max_bytes_per_fetch = 1;
        zero_share.max_requests_per_minute = 0;
        prop_assert_eq!(
            zero_share.validate(),
            Err(LimitsError::Zero("max_requests_per_minute"))
        );

        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: owner_obj,
            max_bytes_per_window: owner_bytes,
            window_ms: win_ms,
            max_concurrent_fetches: conc,
        };
        prop_assert!(owner_limits.validate().is_ok());

        let mut bad_owner = owner_limits;
        bad_owner.window_ms = 0;
        prop_assert_eq!(bad_owner.validate(), Err(LimitsError::Zero("window_ms")));
        bad_owner.window_ms = win_ms;
        bad_owner.max_concurrent_fetches = 0;
        prop_assert_eq!(
            bad_owner.validate(),
            Err(LimitsError::Zero("max_concurrent_fetches"))
        );
    }

    #[test]
    fn plan_fetch_partitions_snapshot_exactly_and_serves_oversized_atomically(
        sizes in prop::collection::vec(0u64..=5_000u64, 0..40),
        max_objects in 1u64..=10u64,
        max_bytes in 1u64..=3_000u64
    ) {
        prop_assert_eq!(FetchCap::Objects.name(), "objects");
        prop_assert_eq!(FetchCap::Bytes.name(), "bytes");

        let limits = ShareServingLimits {
            max_objects_per_fetch: max_objects,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: 60,
        };

        let mut cursor = 0u64;
        let mut total_objects = 0u64;
        let mut total_bytes = 0u64;

        loop {
            let page = plan_fetch(&sizes, cursor, &limits);
            prop_assert_eq!(page.start, cursor);
            prop_assert_eq!(page.is_capped(), !page.is_complete());
            prop_assert_eq!(page.capped_by.is_some(), page.resume_from.is_some());
            prop_assert_eq!(page.is_empty(), page.objects == 0);

            if !sizes.is_empty() && cursor < u64::try_from(sizes.len()).unwrap() {
                prop_assert!(page.objects >= 1);
                prop_assert!(page.objects <= max_objects);
                if page.objects > 1 {
                    prop_assert!(page.bytes <= max_bytes);
                }
            }

            total_objects = total_objects.saturating_add(page.objects);
            total_bytes = total_bytes.saturating_add(page.bytes);

            match page.resume_from {
                Some(next) => {
                    prop_assert_eq!(next, page.end());
                    prop_assert!(next > cursor);
                    cursor = next;
                }
                None => {
                    prop_assert!(page.is_complete());
                    break;
                }
            }
        }

        let expected_objects = u64::try_from(sizes.len()).unwrap();
        let expected_bytes = sizes.iter().copied().fold(0u64, u64::saturating_add);
        prop_assert_eq!(total_objects, expected_objects);
        prop_assert_eq!(total_bytes, expected_bytes);
    }

    #[test]
    fn serving_gate_refusal_isolation_concurrency_and_pruning(
        rpm in 1u32..=5u32,
        conc in 1u32..=4u32,
        now_ms in 0u64..1_000_000u64,
        obj_size in 50u64..=200u64
    ) {
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 1,
            max_bytes_per_window: obj_size,
            window_ms: 10_000,
            max_concurrent_fetches: conc,
        };
        let share_limits = ShareServingLimits {
            max_objects_per_fetch: 10,
            max_bytes_per_fetch: 10_000,
            max_requests_per_minute: rpm,
        };

        let mut gate = ServingGate::new(owner_limits);

        // Refusing on owner aggregate must NOT consume a rate slot.
        let agg_err = gate
            .serve_fetch("owner-1", "share-1", "reader-1", &[obj_size, obj_size], 0, &share_limits, now_ms)
            .unwrap_err();
        prop_assert_eq!(agg_err, ServingRefusal::OwnerAggregateExceeded);
        prop_assert_eq!(agg_err.name(), "owner_aggregate_exceeded");
        prop_assert_eq!(agg_err.retry_after_ms(), None);
        prop_assert!(!agg_err.is_rate_limited());
        prop_assert_eq!(gate.remaining_requests("share-1", "reader-1", &share_limits, now_ms), rpm);

        // Valid single-object fetch succeeds and consumes 1 rate slot.
        let page = gate
            .serve_fetch("owner-1", "share-1", "reader-1", &[obj_size], 0, &share_limits, now_ms)
            .unwrap();
        prop_assert_eq!(page.objects, 1);
        prop_assert_eq!(page.bytes, obj_size);
        prop_assert_eq!(gate.owner_remaining_budget("owner-1", now_ms), (0, 0));
        prop_assert_eq!(gate.remaining_requests("share-1", "reader-1", &share_limits, now_ms), rpm - 1);

        // Concurrency ceiling enforcement + safe no-op end_owner_fetch.
        gate.end_owner_fetch("unknown-owner");
        for _ in 0..conc {
            prop_assert!(gate.begin_owner_fetch("owner-1").is_ok());
        }
        prop_assert_eq!(gate.owner_in_flight_count("owner-1"), conc);
        let conc_err = gate.begin_owner_fetch("owner-1").unwrap_err();
        prop_assert_eq!(conc_err, ServingRefusal::OwnerConcurrencyExceeded);
        prop_assert_eq!(conc_err.name(), "owner_concurrency_exceeded");

        for _ in 0..conc {
            gate.end_owner_fetch("owner-1");
        }
        prop_assert_eq!(gate.owner_in_flight_count("owner-1"), 0);

        // Pruning after both windows expire clears retained windows.
        let after_both = now_ms.saturating_add(RATE_WINDOW_MS).saturating_add(10_000);
        gate.prune(after_both);
        prop_assert_eq!(gate.tracked_rate_windows(), 0);
        prop_assert_eq!(gate.tracked_owner_windows(), 0);
    }
}
