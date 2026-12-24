//! Property-based edge tests for `admission`, `receive_budget`, and `serving_limits`.
//!
//! Producer batch `20261224-180928` (Run 62, Rank #2).

use id_sync::admission::{BRIDGE_ADMISSION_DOMAIN, SYNC_DOMAIN};
use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
use id_sync::serving_limits::{OwnerAggregateLimits, ShareServingLimits, plan_fetch};
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_receive_budget_conservation_and_error_non_mutation(
        max_objects in 1u64..=100,
        max_bytes in 1u64..=100_000,
        req_objects in 0u64..=150,
        req_bytes in 0u64..=150_000,
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let mut metrics = ReceiveHeadroomMetrics::new();
        prop_assert_eq!(budget.remaining_objects(), max_objects);
        prop_assert_eq!(budget.remaining_bytes(), max_bytes);
        prop_assert_eq!(budget.can_accept(req_objects, req_bytes), budget.check(req_objects, req_bytes).is_ok());

        let res = budget.accept(req_objects, req_bytes);
        match res {
            Ok(()) => {
                prop_assert_eq!(budget.remaining_objects(), max_objects - req_objects);
                prop_assert_eq!(budget.remaining_bytes(), max_bytes - req_bytes);
            }
            Err(pause) => {
                prop_assert_eq!(budget.remaining_objects(), max_objects);
                prop_assert_eq!(budget.remaining_bytes(), max_bytes);
                metrics.record_receive_pause(&pause);
                prop_assert_eq!(metrics.total_pauses(), 1);
                prop_assert_eq!(
                    metrics.receive_pause_count(ReceivePause::ObjectLimit)
                        + metrics.receive_pause_count(ReceivePause::ByteLimit),
                    1
                );
                metrics.reset();
                prop_assert!(!metrics.has_recorded_events());
            }
        }
    }

    #[test]
    fn prop_share_serving_limits_effective_clamps_to_ceilings(
        t_obj in 0u64..=50_000,
        t_bytes in 0u64..=500_000_000,
        t_rpm in 0u32..=1_000,
        c_obj in 1u64..=20_000,
        c_bytes in 1u64..=200_000_000,
        c_rpm in 1u32..=500,
    ) {
        let tuned = ShareServingLimits {
            max_objects_per_fetch: t_obj,
            max_bytes_per_fetch: t_bytes,
            max_requests_per_minute: t_rpm,
        };
        let ceilings = ShareServingLimits {
            max_objects_per_fetch: c_obj,
            max_bytes_per_fetch: c_bytes,
            max_requests_per_minute: c_rpm,
        };
        prop_assert_eq!(tuned.validate().is_ok(), t_obj > 0 && t_bytes > 0 && t_rpm > 0);
        prop_assert!(ceilings.validate().is_ok());

        let eff = ShareServingLimits::effective(Some(&tuned), &ceilings);
        prop_assert!(eff.max_objects_per_fetch <= ceilings.max_objects_per_fetch);
        prop_assert!(eff.max_bytes_per_fetch <= ceilings.max_bytes_per_fetch);
        prop_assert!(eff.max_requests_per_minute <= ceilings.max_requests_per_minute);
        prop_assert!(eff.max_objects_per_fetch <= tuned.max_objects_per_fetch);
        prop_assert!(eff.max_bytes_per_fetch <= tuned.max_bytes_per_fetch);
        prop_assert!(eff.max_requests_per_minute <= tuned.max_requests_per_minute);
    }

    #[test]
    fn prop_owner_aggregate_limits_validate_nonzero(
        obj in 0u64..=10,
        bytes in 0u64..=10,
        win in 0u64..=10,
        conc in 0u32..=10,
    ) {
        let lim = OwnerAggregateLimits {
            max_objects_per_window: obj,
            max_bytes_per_window: bytes,
            window_ms: win,
            max_concurrent_fetches: conc,
        };
        prop_assert_eq!(lim.validate().is_ok(), obj > 0 && bytes > 0 && win > 0 && conc > 0);
    }

    #[test]
    fn prop_plan_fetch_bounds_and_cursor_monotonicity(
        sizes in prop::collection::vec(1u64..=1_000, 0..=24),
        from in 0u64..=30,
        max_obj in 1u64..=16,
        max_bytes in 1u64..=4_000,
    ) {
        let limits = ShareServingLimits {
            max_objects_per_fetch: max_obj,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: 60,
        };
        let page = plan_fetch(&sizes, from, &limits);
        prop_assert!(page.end() >= from);
        prop_assert_eq!(page.is_empty(), page.end() == from);
        if from >= sizes.len() as u64 {
            prop_assert!(page.is_empty());
            prop_assert!(page.is_complete());
        }
    }
}

#[test]
fn admission_domains_are_nonempty_and_distinct() {
    assert!(!SYNC_DOMAIN.is_empty());
    assert!(!BRIDGE_ADMISSION_DOMAIN.is_empty());
    assert_ne!(SYNC_DOMAIN, BRIDGE_ADMISSION_DOMAIN);
}
