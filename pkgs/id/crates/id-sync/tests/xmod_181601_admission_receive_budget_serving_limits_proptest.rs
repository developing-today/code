//! Cross-module property-based tests for `admission`, `receive_budget`, and `serving_limits`.
//!
//! Run 38 (`20261223-181601`) — producer-complete, statically audited.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::admission::{BRIDGE_ADMISSION_DOMAIN, SYNC_DOMAIN};
use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
use id_sync::serving_limits::{
    OwnerAggregateLimits, ServingGate, ServingRefusal, ShareServingLimits, plan_fetch,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn receive_budget_tracks_remaining_headroom_and_records_pauses(
        max_objects in 1u64..32,
        max_bytes in 1u64..1024,
        units in prop::collection::vec((1u64..8, 1u64..256), 1..16),
    ) {
        prop_assert_eq!(SYNC_DOMAIN, "id/sync");
        prop_assert_eq!(BRIDGE_ADMISSION_DOMAIN, "id/bridge-batch");

        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let mut metrics = ReceiveHeadroomMetrics::new();
        let mut accepted_objs = 0u64;
        let mut accepted_bytes = 0u64;

        for (objs, bytes) in units {
            let fits_obj = objs <= budget.remaining_objects();
            let fits_bytes = bytes <= budget.remaining_bytes();
            let res = budget.accept_recorded(objs, bytes, &mut metrics);
            if fits_obj && fits_bytes {
                prop_assert!(res.is_ok());
                accepted_objs += objs;
                accepted_bytes += bytes;
            } else {
                let pause = res.expect_err("over-budget unit must pause");
                prop_assert!(!pause.code().is_empty());
                if !fits_obj {
                    prop_assert_eq!(pause, ReceivePause::ObjectLimit);
                } else {
                    prop_assert_eq!(pause, ReceivePause::ByteLimit);
                }
            }
            prop_assert_eq!(budget.remaining_objects(), max_objects - accepted_objs);
            prop_assert_eq!(budget.remaining_bytes(), max_bytes - accepted_bytes);
        }

        let snap = metrics.snapshot();
        prop_assert_eq!(
            snap.total_pauses(),
            snap.receive_pause_count(ReceivePause::ObjectLimit)
                + snap.receive_pause_count(ReceivePause::ByteLimit)
        );
    }

    #[test]
    fn serving_limits_effective_clamping_and_validation(
        plat_objs in 1u64..500,
        plat_bytes in 1u64..100_000,
        plat_rpm in 1u32..120,
        tuned_objs in 1u64..1000,
        tuned_bytes in 1u64..200_000,
        tuned_rpm in 1u32..240,
    ) {
        let platform = ShareServingLimits {
            max_objects_per_fetch: plat_objs,
            max_bytes_per_fetch: plat_bytes,
            max_requests_per_minute: plat_rpm,
        };
        let tuned = ShareServingLimits {
            max_objects_per_fetch: tuned_objs,
            max_bytes_per_fetch: tuned_bytes,
            max_requests_per_minute: tuned_rpm,
        };
        prop_assert!(platform.validate().is_ok());
        prop_assert!(tuned.validate().is_ok());

        let eff = ShareServingLimits::effective(Some(&tuned), &platform);
        prop_assert_eq!(eff.max_objects_per_fetch, tuned_objs.min(plat_objs));
        prop_assert_eq!(eff.max_bytes_per_fetch, tuned_bytes.min(plat_bytes));
        prop_assert_eq!(eff.max_requests_per_minute, tuned_rpm.min(plat_rpm));

        // Zero values fail validation.
        let zero_share = ShareServingLimits {
            max_objects_per_fetch: 0,
            ..platform
        };
        prop_assert!(zero_share.validate().is_err());

        let zero_owner = OwnerAggregateLimits {
            max_objects_per_window: 0,
            max_bytes_per_window: 1024,
            window_ms: 60_000,
            max_concurrent_fetches: 2,
        };
        prop_assert!(zero_owner.validate().is_err());
    }

    #[test]
    fn plan_fetch_and_serving_gate_never_drop_or_split_objects(
        sizes in prop::collection::vec(1u64..128, 0..24),
        max_objs in 1u64..8,
        max_bytes in 1u64..200,
        now_ms in 1_000u64..50_000,
    ) {
        let limits = ShareServingLimits {
            max_objects_per_fetch: max_objs,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: 64,
        };
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 10_000,
            max_bytes_per_window: 1_000_000,
            window_ms: 60_000,
            max_concurrent_fetches: 4,
        };
        let mut gate = ServingGate::new(owner_limits);

        let mut cursor = 0u64;
        let mut total_objs = 0u64;
        let mut total_bytes = 0u64;
        for _ in 0..=sizes.len() + 2 {
            let planned = plan_fetch(&sizes, cursor, &limits);
            let served = gate
                .serve_fetch("owner-1", "share-1", "reader-1", &sizes, cursor, &limits, now_ms)
                .expect("serving gate accepts within generous owner budget");
            prop_assert_eq!(served, planned);
            prop_assert_eq!(served.capped_by.is_some(), served.resume_from.is_some());
            total_objs += served.objects;
            total_bytes += served.bytes;
            match served.resume_from {
                Some(next) => {
                    prop_assert!(next > cursor);
                    cursor = next;
                }
                None => break,
            }
        }
        prop_assert_eq!(total_objs, sizes.len() as u64);
        prop_assert_eq!(total_bytes, sizes.iter().copied().sum::<u64>());

        // Concurrency ceiling enforcement.
        for _ in 0..owner_limits.max_concurrent_fetches {
            prop_assert!(gate.begin_owner_fetch("owner-1").is_ok());
        }
        prop_assert_eq!(
            gate.begin_owner_fetch("owner-1"),
            Err(ServingRefusal::OwnerConcurrencyExceeded)
        );
        for _ in 0..owner_limits.max_concurrent_fetches {
            gate.end_owner_fetch("owner-1");
        }
    }
}
