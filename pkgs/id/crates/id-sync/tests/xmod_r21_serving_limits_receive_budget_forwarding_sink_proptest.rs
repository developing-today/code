#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Cross-module property-based contract tests for `serving_limits`, `receive_budget`,
//! and `forwarding_sink` (Run 21, `id-sync`).
//!
//! Refs #2036, Refs #2249, Refs #4406, Refs #5534, Refs #5800, Refs #5802,
//! Refs #14841, Refs #15912, Refs #24492.

use id_caps::revocation_freshness::FreshnessRefusal;
use id_sync::forwarding_sink::DropLocal;
use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
use id_sync::serving_limits::{
    OwnerAggregateLimits, ServingGate, ServingRefusal, ShareServingLimits, plan_fetch,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Repeatedly calling `plan_fetch` from `resume_from` partitions the entire snapshot cut
    /// into disjoint contiguous pages that cover every object exactly once and conserve bytes.
    #[test]
    fn plan_fetch_pages_partition_snapshot_cut_without_loss(
        sizes in prop::collection::vec(0u64..=4096u64, 0..=40),
        max_objects in 1u64..=10u64,
        max_bytes in 1u64..=8192u64,
    ) {
        let limits = ShareServingLimits {
            max_objects_per_fetch: max_objects,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: 60,
        };
        prop_assert!(limits.validate().is_ok());

        let mut cursor = 0u64;
        let mut total_objects = 0u64;
        let mut total_bytes = 0u64;
        let expected_objects = u64::try_from(sizes.len()).unwrap_or(u64::MAX);
        let expected_bytes: u64 = sizes.iter().copied().fold(0u64, u64::saturating_add);

        loop {
            let page = plan_fetch(&sizes, cursor, &limits);
            prop_assert_eq!(page.start, cursor);
            prop_assert_eq!(page.capped_by.is_some(), page.resume_from.is_some());

            if cursor < expected_objects {
                prop_assert!(page.objects >= 1);
            } else {
                prop_assert_eq!(page.objects, 0);
                prop_assert_eq!(page.bytes, 0);
            }

            total_objects = total_objects.saturating_add(page.objects);
            total_bytes = total_bytes.saturating_add(page.bytes);

            if let Some(next) = page.resume_from {
                prop_assert_eq!(next, cursor + page.objects);
                cursor = next;
            } else {
                break;
            }
        }

        prop_assert_eq!(total_objects, expected_objects);
        prop_assert_eq!(total_bytes, expected_bytes);
    }

    /// `ShareServingLimits::effective` never exceeds platform ceilings, and `ServingGate`
    /// refuses fetches that exceed owner concurrency without consuming rate slots.
    #[test]
    fn serving_limits_effective_clamps_to_platform_ceiling(
        owner_objs in 1u64..=50_000u64,
        owner_bytes in 1u64..=200_000_000u64,
        owner_rpm in 1u32..=1_000u32,
        ceil_objs in 1u64..=50_000u64,
        ceil_bytes in 1u64..=200_000_000u64,
        ceil_rpm in 1u32..=1_000u32,
    ) {
        let tuned = ShareServingLimits {
            max_objects_per_fetch: owner_objs,
            max_bytes_per_fetch: owner_bytes,
            max_requests_per_minute: owner_rpm,
        };
        let ceiling = ShareServingLimits {
            max_objects_per_fetch: ceil_objs,
            max_bytes_per_fetch: ceil_bytes,
            max_requests_per_minute: ceil_rpm,
        };

        let eff = ShareServingLimits::effective(Some(&tuned), &ceiling);
        prop_assert!(eff.max_objects_per_fetch <= ceiling.max_objects_per_fetch);
        prop_assert!(eff.max_bytes_per_fetch <= ceiling.max_bytes_per_fetch);
        prop_assert!(eff.max_requests_per_minute <= ceiling.max_requests_per_minute);
        // Production effective(): None owner -> v1_defaults clamped to ceilings.
        let defaults = ShareServingLimits::v1_defaults();
        let eff_none = ShareServingLimits::effective(None, &ceiling);
        prop_assert_eq!(eff_none.max_objects_per_fetch, defaults.max_objects_per_fetch.min(ceil_objs));
        prop_assert_eq!(eff_none.max_bytes_per_fetch, defaults.max_bytes_per_fetch.min(ceil_bytes));
        prop_assert_eq!(eff_none.max_requests_per_minute, defaults.max_requests_per_minute.min(ceil_rpm));

        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 100,
            max_bytes_per_window: 10_000,
            window_ms: 60_000,
            max_concurrent_fetches: 1,
        };
        prop_assert!(owner_limits.validate().is_ok());
        let mut gate = ServingGate::new(owner_limits);
        prop_assert_eq!(gate.begin_owner_fetch("owner-a"), Ok(()));
        prop_assert_eq!(
            gate.begin_owner_fetch("owner-a"),
            Err(ServingRefusal::OwnerConcurrencyExceeded)
        );
        gate.end_owner_fetch("owner-a");
        prop_assert_eq!(gate.begin_owner_fetch("owner-a"), Ok(()));
    }

    /// `ReceiveBudget::accept_recorded` is atomic: rejected chunks never decrement either
    /// dimension, accepted chunks conserve headroom, and `ReceiveHeadroomMetrics` tallies
    /// every pause and freshness refusal accurately.
    #[test]
    fn receive_budget_atomicity_and_metrics_conservation(
        max_objects in 0u64..=100u64,
        max_bytes in 0u64..=10_000u64,
        chunks in prop::collection::vec((0u64..=20u64, 0u64..=2_000u64), 0..=25),
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let mut metrics = ReceiveHeadroomMetrics::new();
        let mut spent_objects = 0u64;
        let mut spent_bytes = 0u64;
        let mut expected_obj_pauses = 0u64;
        let mut expected_byte_pauses = 0u64;

        for (objs, bytes) in chunks {
            let before = budget;
            match budget.accept_recorded(objs, bytes, &mut metrics) {
                Ok(()) => {
                    spent_objects += objs;
                    spent_bytes += bytes;
                    prop_assert_eq!(budget.remaining_objects(), max_objects - spent_objects);
                    prop_assert_eq!(budget.remaining_bytes(), max_bytes - spent_bytes);
                }
                Err(ReceivePause::ObjectLimit) => {
                    prop_assert_eq!(budget, before);
                    prop_assert!(objs > before.remaining_objects());
                    expected_obj_pauses += 1;
                }
                Err(ReceivePause::ByteLimit) => {
                    prop_assert_eq!(budget, before);
                    prop_assert!(objs <= before.remaining_objects());
                    prop_assert!(bytes > before.remaining_bytes());
                    expected_byte_pauses += 1;
                }
            }
        }

        let snap = metrics.snapshot();
        prop_assert_eq!(snap.receive_pause_count(ReceivePause::ObjectLimit), expected_obj_pauses);
        prop_assert_eq!(snap.receive_pause_count(ReceivePause::ByteLimit), expected_byte_pauses);
        prop_assert_eq!(snap.total_pauses(), expected_obj_pauses + expected_byte_pauses);

        // Exercise freshness refusal accounting and verify `DropLocal` implements Debug/Default.
        let never = FreshnessRefusal::NeverConfirmed;
        metrics.record_freshness_refusal(&never);
        prop_assert_eq!(metrics.freshness_refusal_count(&never), 1);
        prop_assert_eq!(metrics.total_freshness_refusals(), 1);
        let sink = DropLocal::default();
        prop_assert!(!format!("{sink:?}").is_empty(), "condition must hold");
    }
}
