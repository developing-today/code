//! Property-based tests for `id_sync::serving_limits`.
//!
//! Covers `ShareServingLimits::effective` ceiling clamping and `validate`
//! zero-field refusal, `OwnerAggregateLimits::validate`, `plan_fetch` exact
//! snapshot partitioning and atomic oversize-object preservation, `RateLimiter`
//! fixed-window admission/refusal/rollover/pruning invariants,
//! `OwnerAggregateTracker` all-or-nothing budget charging and concurrency
//! tracking, `ServingGate` cross-layer non-consumption on refusal, and
//! JSON round-trips for wire outcome types.

use id_sync::serving_limits::{
    FetchCap, FetchPage, LimitsError, OwnerAggregateLimits, OwnerAggregateTracker, RATE_WINDOW_MS,
    RateLimiter, ServingGate, ServingRefusal, ShareServingLimits, plan_fetch,
};
use proptest::prelude::*;

fn arb_share_limits() -> impl Strategy<Value = ShareServingLimits> {
    (1_u64..=64_u64, 1_u64..=4096_u64, 1_u32..=32_u32).prop_map(
        |(max_objects_per_fetch, max_bytes_per_fetch, max_requests_per_minute)| {
            ShareServingLimits {
                max_objects_per_fetch,
                max_bytes_per_fetch,
                max_requests_per_minute,
            }
        },
    )
}

fn arb_owner_limits() -> impl Strategy<Value = OwnerAggregateLimits> {
    (
        1_u64..=256_u64,
        1_u64..=16_384_u64,
        1_u64..=120_000_u64,
        1_u32..=16_u32,
    )
        .prop_map(
            |(max_objects_per_window, max_bytes_per_window, window_ms, max_concurrent_fetches)| {
                OwnerAggregateLimits {
                    max_objects_per_window,
                    max_bytes_per_window,
                    window_ms,
                    max_concurrent_fetches,
                }
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn share_limits_effective_clamps_to_platform_ceilings(
        owner_tuned in prop::option::of(arb_share_limits()),
        ceilings in arb_share_limits(),
    ) {
        let eff = ShareServingLimits::effective(owner_tuned.as_ref(), &ceilings);
        prop_assert!(eff.max_objects_per_fetch <= ceilings.max_objects_per_fetch);
        prop_assert!(eff.max_bytes_per_fetch <= ceilings.max_bytes_per_fetch);
        prop_assert!(eff.max_requests_per_minute <= ceilings.max_requests_per_minute);

        let base = owner_tuned.unwrap_or_else(ShareServingLimits::v1_defaults);
        prop_assert_eq!(
            eff.max_objects_per_fetch,
            base.max_objects_per_fetch.min(ceilings.max_objects_per_fetch)
        );
        prop_assert_eq!(
            eff.max_bytes_per_fetch,
            base.max_bytes_per_fetch.min(ceilings.max_bytes_per_fetch)
        );
        prop_assert_eq!(
            eff.max_requests_per_minute,
            base.max_requests_per_minute.min(ceilings.max_requests_per_minute)
        );
        prop_assert_eq!(eff.validate(), Ok(()));
    }

    #[test]
    fn limits_validate_rejects_any_zero_field_by_name(
        max_obj in 0_u64..=8_u64,
        max_bytes in 0_u64..=8_u64,
        max_rpm in 0_u32..=8_u32,
        window_ms in 0_u64..=8_u64,
        max_conc in 0_u32..=8_u32,
    ) {
        let share = ShareServingLimits {
            max_objects_per_fetch: max_obj,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: max_rpm,
        };
        let expected_share = if max_obj == 0 {
            Err(LimitsError::Zero("max_objects_per_fetch"))
        } else if max_bytes == 0 {
            Err(LimitsError::Zero("max_bytes_per_fetch"))
        } else if max_rpm == 0 {
            Err(LimitsError::Zero("max_requests_per_minute"))
        } else {
            Ok(())
        };
        prop_assert_eq!(share.validate(), expected_share);

        let owner = OwnerAggregateLimits {
            max_objects_per_window: max_obj,
            max_bytes_per_window: max_bytes,
            window_ms,
            max_concurrent_fetches: max_conc,
        };
        let expected_owner = if max_obj == 0 {
            Err(LimitsError::Zero("max_objects_per_window"))
        } else if max_bytes == 0 {
            Err(LimitsError::Zero("max_bytes_per_window"))
        } else if window_ms == 0 {
            Err(LimitsError::Zero("window_ms"))
        } else if max_conc == 0 {
            Err(LimitsError::Zero("max_concurrent_fetches"))
        } else {
            Ok(())
        };
        prop_assert_eq!(owner.validate(), expected_owner);
    }

    #[test]
    fn plan_fetch_partitions_snapshot_exactly_without_dropping_or_duplicating(
        sizes in prop::collection::vec(0_u64..=2048_u64, 0..=40),
        max_objects in 1_u64..=12_u64,
        max_bytes in 1_u64..=1024_u64,
    ) {
        let limits = ShareServingLimits {
            max_objects_per_fetch: max_objects,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: 60,
        };

        let mut cursor = 0_u64;
        let mut total_objects = 0_u64;
        let mut total_bytes = 0_u64;
        let mut pages = 0_usize;

        loop {
            let page = plan_fetch(&sizes, cursor, &limits);
            prop_assert_eq!(page.start, cursor);
            prop_assert_eq!(page.capped_by.is_some(), page.resume_from.is_some());

            // Multi-object pages never exceed either cap; single-object pages may exceed
            // max_bytes when one atomic object is larger than the cap.
            if page.objects > 1 {
                prop_assert!(page.objects <= limits.max_objects_per_fetch);
                prop_assert!(page.bytes <= limits.max_bytes_per_fetch);
            }

            // Verify page byte sum matches the exact slice range.
            let Ok(start_usize) = usize::try_from(page.start) else {
                return Err(TestCaseError::fail("start_usize conversion"));
            };
            let Ok(count_usize) = usize::try_from(page.objects) else {
                return Err(TestCaseError::fail("count_usize conversion"));
            };
            let slice_sum: u64 = sizes[start_usize..start_usize + count_usize]
                .iter()
                .copied()
                .fold(0_u64, u64::saturating_add);
            prop_assert_eq!(page.bytes, slice_sum);

            total_objects += page.objects;
            total_bytes = total_bytes.saturating_add(page.bytes);
            pages += 1;

            match page.resume_from {
                Some(next) => {
                    prop_assert!(page.objects >= 1);
                    prop_assert_eq!(next, cursor + page.objects);
                    prop_assert!(next < u64::try_from(sizes.len()).unwrap_or(u64::MAX));
                    cursor = next;
                }
                None => break,
            }
            prop_assert!(pages <= sizes.len() + 1);
        }

        prop_assert_eq!(total_objects, u64::try_from(sizes.len()).unwrap_or(u64::MAX));
        let expected_total_bytes = sizes.iter().copied().fold(0_u64, u64::saturating_add);
        prop_assert_eq!(total_bytes, expected_total_bytes);

        // Starting past the end always returns an empty completed page.
        let past_end = u64::try_from(sizes.len()).unwrap_or(u64::MAX);
        let empty = plan_fetch(&sizes, past_end, &limits);
        prop_assert_eq!(empty.objects, 0);
        prop_assert_eq!(empty.bytes, 0);
        prop_assert_eq!(empty.capped_by, None);
        prop_assert_eq!(empty.resume_from, None);
    }

    #[test]
    fn rate_limiter_fixed_window_refusal_rollover_and_prune_equivalence(
        cap in 1_u32..=12_u32,
        start_ms in 0_u64..1_000_000_u64,
        offset_in_window in 0_u64..RATE_WINDOW_MS,
        extra_retries in 1_usize..=5_usize,
    ) {
        let limits = ShareServingLimits {
            max_objects_per_fetch: 10,
            max_bytes_per_fetch: 1024,
            max_requests_per_minute: cap,
        };
        let mut limiter = RateLimiter::new();

        for _ in 0..cap {
            prop_assert_eq!(limiter.check("share-a", "reader-1", &limits, start_ms), Ok(()));
        }

        // Refused retries inside the window return exact remaining delay and do not extend window.
        let check_at = start_ms.saturating_add(offset_in_window);
        let expected_retry = start_ms
            .saturating_add(RATE_WINDOW_MS)
            .saturating_sub(check_at);
        for _ in 0..extra_retries {
            prop_assert_eq!(
                limiter.check("share-a", "reader-1", &limits, check_at),
                Err(ServingRefusal::RateLimited {
                    retry_after_ms: expected_retry,
                })
            );
        }

        // Another reader on the same share is unaffected.
        prop_assert_eq!(
            limiter.check("share-a", "reader-2", &limits, check_at),
            Ok(())
        );

        // Once the window rolls over, pruning and admitting both succeed cleanly.
        let rollover = start_ms.saturating_add(RATE_WINDOW_MS);
        limiter.prune(rollover);
        prop_assert_eq!(limiter.check("share-a", "reader-1", &limits, rollover), Ok(()));
    }

    #[test]
    fn owner_aggregate_tracker_all_or_nothing_charge_and_concurrency(
        limits in arb_owner_limits(),
        start_ms in 0_u64..1_000_000_u64,
        first_obj in 0_u64..=300_u64,
        first_bytes in 0_u64..=20_000_u64,
    ) {
        let mut tracker = OwnerAggregateTracker::new(limits);
        prop_assert_eq!(tracker.limits(), &limits);

        let fits = first_obj <= limits.max_objects_per_window
            && first_bytes <= limits.max_bytes_per_window;
        let res = tracker.charge("owner-1", first_obj, first_bytes, start_ms);
        if fits {
            prop_assert_eq!(res, Ok(()));
            // Exact remaining headroom must still fit.
            let rem_obj = limits.max_objects_per_window - first_obj;
            let rem_bytes = limits.max_bytes_per_window - first_bytes;
            prop_assert_eq!(tracker.charge("owner-1", rem_obj, rem_bytes, start_ms), Ok(()));
            // Any further non-zero charge in the same window is refused.
            prop_assert_eq!(
                tracker.charge("owner-1", 1, 0, start_ms),
                Err(ServingRefusal::OwnerAggregateExceeded)
            );
            prop_assert_eq!(
                tracker.charge("owner-1", 0, 1, start_ms),
                Err(ServingRefusal::OwnerAggregateExceeded)
            );
        } else {
            prop_assert_eq!(res, Err(ServingRefusal::OwnerAggregateExceeded));
            // Refused charge applied nothing, so full ceiling is still available.
            prop_assert_eq!(
                tracker.charge(
                    "owner-1",
                    limits.max_objects_per_window,
                    limits.max_bytes_per_window,
                    start_ms,
                ),
                Ok(())
            );
        }

        // Concurrency ceiling enforcement + underflow-safe end_fetch.
        for _ in 0..limits.max_concurrent_fetches {
            prop_assert_eq!(tracker.begin_fetch("owner-1"), Ok(()));
        }
        prop_assert_eq!(
            tracker.begin_fetch("owner-1"),
            Err(ServingRefusal::OwnerConcurrencyExceeded)
        );
        for _ in 0..=limits.max_concurrent_fetches {
            tracker.end_fetch("owner-1");
        }
        prop_assert_eq!(tracker.begin_fetch("owner-1"), Ok(()));
        tracker.end_fetch("owner-1");

        // Rollover resets budget cleanly.
        let after_window = start_ms.saturating_add(limits.window_ms);
        tracker.prune(after_window);
        prop_assert_eq!(tracker.charge("owner-1", 1, 1, after_window), Ok(()));
    }

    #[test]
    fn serving_gate_aggregate_refusal_preserves_rate_slot_and_serde_roundtrips(
        obj_size in 10_u64..=500_u64,
        start_ms in 0_u64..1_000_000_u64,
    ) {
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 1,
            max_bytes_per_window: obj_size,
            window_ms: 10_000,
            max_concurrent_fetches: 2,
        };
        let share_limits = ShareServingLimits {
            max_objects_per_fetch: 5,
            max_bytes_per_fetch: obj_size.saturating_mul(2),
            max_requests_per_minute: 1,
        };
        let mut gate = ServingGate::new(owner_limits);

        // Request exceeding owner aggregate byte budget is refused and does NOT consume the 1 rpm slot.
        let oversized = [obj_size + 1];
        prop_assert_eq!(
            gate.serve_fetch(
                "owner-x",
                "share-1",
                "reader-1",
                &oversized,
                0,
                &share_limits,
                start_ms,
            ),
            Err(ServingRefusal::OwnerAggregateExceeded)
        );

        // Because the rate slot was preserved, a fitting fetch succeeds in the same millisecond.
        let fitting = [obj_size];
        let Ok(page) = gate.serve_fetch(
            "owner-x",
            "share-1",
            "reader-1",
            &fitting,
            0,
            &share_limits,
            start_ms,
        ) else {
            return Err(TestCaseError::fail("fitting fetch should succeed after aggregate refusal"));
        };
        prop_assert_eq!(page.objects, 1);
        prop_assert_eq!(page.bytes, obj_size);

        // Now the 1 rpm rate limit trips for the same reader.
        prop_assert!(matches!(
            gate.serve_fetch(
                "owner-x",
                "share-1",
                "reader-1",
                &fitting,
                0,
                &share_limits,
                start_ms,
            ),
            Err(ServingRefusal::RateLimited { .. })
        ), "expected Err(RateLimited)");

        // JSON serde round-trip for FetchPage, FetchCap, and ServingRefusal.
        let Ok(page_json) = serde_json::to_string(&page) else {
            return Err(TestCaseError::fail("FetchPage serialize failed"));
        };
        let Ok(page_back) = serde_json::from_str::<FetchPage>(&page_json) else {
            return Err(TestCaseError::fail("FetchPage deserialize failed"));
        };
        prop_assert_eq!(page_back, page);

        for cap in [FetchCap::Objects, FetchCap::Bytes] {
            let Ok(s) = serde_json::to_string(&cap) else {
                return Err(TestCaseError::fail("FetchCap serialize failed"));
            };
            let Ok(back) = serde_json::from_str::<FetchCap>(&s) else {
                return Err(TestCaseError::fail("FetchCap deserialize failed"));
            };
            prop_assert_eq!(back, cap);
            prop_assert_eq!(s, format!("\"{}\"", cap.name()));
        }

        for refusal in [
            ServingRefusal::RateLimited { retry_after_ms: 42 },
            ServingRefusal::OwnerAggregateExceeded,
            ServingRefusal::OwnerConcurrencyExceeded,
        ] {
            let Ok(s) = serde_json::to_string(&refusal) else {
                return Err(TestCaseError::fail("ServingRefusal serialize failed"));
            };
            let Ok(back) = serde_json::from_str::<ServingRefusal>(&s) else {
                return Err(TestCaseError::fail("ServingRefusal deserialize failed"));
            };
            prop_assert_eq!(back, refusal);
            prop_assert!(!refusal.name().is_empty());
        }
    }
}
