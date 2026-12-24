#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

//! Property-based tests for `id_sync::serving_limits` and `id_sync::receive_budget`.
//!
//! Verifies effective ceiling clamping, fetch page planning and resumption invariants,
//! rate/aggregate refusal non-charging isolation, and receive budget exhaustion/metrics
//! accounting.

use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
use id_sync::serving_limits::{
    FetchCap, LimitsError, OwnerAggregateLimits, RATE_WINDOW_MS, ServingGate, ServingRefusal,
    ShareServingLimits, plan_fetch,
};
use proptest::prelude::*;

fn arb_nonzero_share_limits() -> impl Strategy<Value = ShareServingLimits> {
    (1u64..=32, 1u64..=4096, 1u32..=16).prop_map(
        |(max_objects_per_fetch, max_bytes_per_fetch, max_requests_per_minute)| {
            ShareServingLimits {
                max_objects_per_fetch,
                max_bytes_per_fetch,
                max_requests_per_minute,
            }
        },
    )
}

proptest! {
    #[test]
    fn effective_limits_never_exceed_platform_ceilings(
        owner in proptest::option::of(arb_nonzero_share_limits()),
        ceilings in arb_nonzero_share_limits(),
    ) {
        let eff = ShareServingLimits::effective(owner.as_ref(), &ceilings);
        prop_assert!(eff.max_objects_per_fetch <= ceilings.max_objects_per_fetch);
        prop_assert!(eff.max_bytes_per_fetch <= ceilings.max_bytes_per_fetch);
        prop_assert!(eff.max_requests_per_minute <= ceilings.max_requests_per_minute);
        prop_assert!(eff.validate().is_ok());

        if let Some(tuned) = owner {
            prop_assert_eq!(
                eff.max_objects_per_fetch,
                tuned.max_objects_per_fetch.min(ceilings.max_objects_per_fetch)
            );
            prop_assert_eq!(
                eff.max_bytes_per_fetch,
                tuned.max_bytes_per_fetch.min(ceilings.max_bytes_per_fetch)
            );
            prop_assert_eq!(
                eff.max_requests_per_minute,
                tuned.max_requests_per_minute.min(ceilings.max_requests_per_minute)
            );
        } else {
            prop_assert_eq!(eff, ceilings);
        }
    }

    #[test]
    fn zero_field_rejected_by_share_and_owner_validation(
        which_share in 0u8..3,
        which_owner in 0u8..4,
    ) {
        let mut s = ShareServingLimits::v1_defaults();
        match which_share {
            0 => s.max_objects_per_fetch = 0,
            1 => s.max_bytes_per_fetch = 0,
            _ => s.max_requests_per_minute = 0,
        }
        prop_assert!(matches!(s.validate(), Err(LimitsError::Zero(_))));

        let mut o = OwnerAggregateLimits {
            max_objects_per_window: 100,
            max_bytes_per_window: 10_000,
            window_ms: 60_000,
            max_concurrent_fetches: 4,
        };
        match which_owner {
            0 => o.max_objects_per_window = 0,
            1 => o.max_bytes_per_window = 0,
            2 => o.window_ms = 0,
            _ => o.max_concurrent_fetches = 0,
        }
        prop_assert!(matches!(o.validate(), Err(LimitsError::Zero(_))));
    }

    #[test]
    fn plan_fetch_paginates_complete_stream_without_loss_or_duplication(
        sizes in prop::collection::vec(1u64..=512, 0..=40),
        max_objects in 1u64..=10,
        max_bytes in 512u64..=2048,
    ) {
        let limits = ShareServingLimits {
            max_objects_per_fetch: max_objects,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: 60,
        };

        let mut cursor = 0u64;
        let mut total_objects = 0u64;
        let mut total_bytes = 0u64;
        let mut steps = 0usize;

        loop {
            let page = plan_fetch(&sizes, cursor, &limits);
            prop_assert_eq!(page.start, cursor);
            prop_assert!(page.objects <= limits.max_objects_per_fetch);
            prop_assert!(page.bytes <= limits.max_bytes_per_fetch);

            total_objects += page.objects;
            total_bytes += page.bytes;

            match page.resume_from {
                Some(next) => {
                    prop_assert!(page.capped_by.is_some());
                    prop_assert!(next > cursor);
                    prop_assert_eq!(next, cursor + page.objects);
                    cursor = next;
                }
                None => {
                    prop_assert_eq!(page.capped_by, None);
                    break;
                }
            }
            steps += 1;
            prop_assert!(steps <= sizes.len() + 1);
        }

        prop_assert_eq!(total_objects, sizes.len() as u64);
        prop_assert_eq!(total_bytes, sizes.iter().sum::<u64>());
    }

    #[test]
    fn plan_fetch_reports_byte_cap_when_next_object_exceeds_byte_budget(
        first_size in 1u64..=100,
        second_size in 101u64..=300,
    ) {
        let sizes = [first_size, second_size];
        let limits = ShareServingLimits {
            max_objects_per_fetch: 10,
            max_bytes_per_fetch: first_size + second_size - 1,
            max_requests_per_minute: 10,
        };
        let page = plan_fetch(&sizes, 0, &limits);
        prop_assert_eq!(page.objects, 1);
        prop_assert_eq!(page.bytes, first_size);
        prop_assert_eq!(page.capped_by, Some(FetchCap::Bytes));
        prop_assert_eq!(page.resume_from, Some(1));
    }

    #[test]
    fn serving_gate_refused_aggregate_does_not_burn_rate_window(
        max_req in 1u32..=5,
        now_ms in 0u64..=1_000_000,
    ) {
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 1,
            max_bytes_per_window: 100,
            window_ms: RATE_WINDOW_MS,
            max_concurrent_fetches: 2,
        };
        let share_limits = ShareServingLimits {
            max_objects_per_fetch: 5,
            max_bytes_per_fetch: 500,
            max_requests_per_minute: max_req,
        };
        let mut gate = ServingGate::new(owner_limits);

        // Request exceeding owner aggregate window must fail with OwnerAggregateExceeded
        // without consuming any of the reader's rate-limit slots.
        let refusal = gate.serve_fetch(
            "owner-a",
            "share-a",
            "reader-a",
            &[60, 60],
            0,
            &share_limits,
            now_ms,
        );
        prop_assert_eq!(refusal, Err(ServingRefusal::OwnerAggregateExceeded));

        // Now a smaller request fitting within the aggregate window still succeeds on the
        // first slot, proving the refused call did not charge the rate limiter.
        let ok_page = gate.serve_fetch(
            "owner-a",
            "share-a",
            "reader-a",
            &[50],
            0,
            &share_limits,
            now_ms,
        );
        prop_assert!(ok_page.is_ok());
    }

    #[test]
    fn serving_gate_concurrency_limit_enforced_and_released(
        max_conc in 1u32..=6,
    ) {
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 100,
            max_bytes_per_window: 10_000,
            window_ms: RATE_WINDOW_MS,
            max_concurrent_fetches: max_conc,
        };
        let mut gate = ServingGate::new(owner_limits);

        for _ in 0..max_conc {
            prop_assert_eq!(gate.begin_owner_fetch("owner-a"), Ok(()));
        }
        prop_assert_eq!(
            gate.begin_owner_fetch("owner-a"),
            Err(ServingRefusal::OwnerConcurrencyExceeded)
        );
        gate.end_owner_fetch("owner-a");
        prop_assert_eq!(gate.begin_owner_fetch("owner-a"), Ok(()));
    }

    #[test]
    fn receive_budget_conservation_and_pause_metrics(
        max_objects in 1u64..=30,
        max_bytes in 1u64..=1000,
        batches in prop::collection::vec((1u64..=5, 1u64..=200), 1..=25),
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let mut metrics = ReceiveHeadroomMetrics::new();
        let mut accepted_objects = 0u64;
        let mut accepted_bytes = 0u64;
        let mut expected_obj_pauses = 0u64;
        let mut expected_byte_pauses = 0u64;

        for (objs, bytes) in batches {
            let rem_obj_before = budget.remaining_objects();
            let rem_bytes_before = budget.remaining_bytes();
            match budget.accept_recorded(objs, bytes, &mut metrics) {
                Ok(()) => {
                    accepted_objects += objs;
                    accepted_bytes += bytes;
                    prop_assert_eq!(budget.remaining_objects(), rem_obj_before - objs);
                    prop_assert_eq!(budget.remaining_bytes(), rem_bytes_before - bytes);
                }
                Err(ReceivePause::ObjectLimit) => {
                    expected_obj_pauses += 1;
                    prop_assert!(objs > rem_obj_before);
                    prop_assert_eq!(budget.remaining_objects(), rem_obj_before);
                    prop_assert_eq!(budget.remaining_bytes(), rem_bytes_before);
                }
                Err(ReceivePause::ByteLimit) => {
                    expected_byte_pauses += 1;
                    prop_assert!(objs <= rem_obj_before);
                    prop_assert!(bytes > rem_bytes_before);
                    prop_assert_eq!(budget.remaining_objects(), rem_obj_before);
                    prop_assert_eq!(budget.remaining_bytes(), rem_bytes_before);
                }
            }
        }

        prop_assert_eq!(accepted_objects + budget.remaining_objects(), max_objects);
        prop_assert_eq!(accepted_bytes + budget.remaining_bytes(), max_bytes);
        prop_assert_eq!(
            budget.is_exhausted(),
            budget.remaining_objects() == 0 || budget.remaining_bytes() == 0
        );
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
            expected_obj_pauses + expected_byte_pauses
        );
    }
}
