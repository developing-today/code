//! Complementary property-based tests for `id_sync::serving_limits` (#5802, #14841).
//!
//! Covers effective-limit clamping lattice & idempotence, validation precedence,
//! exact snapshot paging & oversize-object atomicity, deterministic cap tie-breaking,
//! rate-window isolation/pruning, owner-aggregate all-or-nothing charging & in-flight
//! retention, `ServingGate` rate-slot preservation on aggregate refusal, and wire
//! JSON round-trips with `deny_unknown_fields`.

use id_sync::serving_limits::{
    FetchCap, FetchPage, LimitsError, OwnerAggregateLimits, OwnerAggregateTracker, RATE_WINDOW_MS,
    RateLimiter, ServingGate, ServingRefusal, ShareServingLimits, plan_fetch,
};
use proptest::prelude::*;

fn arb_share_limits() -> impl Strategy<Value = ShareServingLimits> {
    (
        any::<u64>(),
        any::<u64>(),
        any::<u32>(),
    )
        .prop_map(|(max_objects_per_fetch, max_bytes_per_fetch, max_requests_per_minute)| {
            ShareServingLimits {
                max_objects_per_fetch,
                max_bytes_per_fetch,
                max_requests_per_minute,
            }
        })
}

fn arb_owner_limits() -> impl Strategy<Value = OwnerAggregateLimits> {
    (
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        any::<u32>(),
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
    #[test]
    fn prop_effective_clamping_lattice_and_idempotence(
        owner_tuned in prop::option::of(arb_share_limits()),
        platform_ceilings in arb_share_limits(),
    ) {
        let eff = ShareServingLimits::effective(owner_tuned.as_ref(), &platform_ceilings);
        let base = owner_tuned.unwrap_or_else(ShareServingLimits::v1_defaults);

        prop_assert_eq!(
            eff.max_objects_per_fetch,
            base.max_objects_per_fetch.min(platform_ceilings.max_objects_per_fetch)
        );
        prop_assert_eq!(
            eff.max_bytes_per_fetch,
            base.max_bytes_per_fetch.min(platform_ceilings.max_bytes_per_fetch)
        );
        prop_assert_eq!(
            eff.max_requests_per_minute,
            base.max_requests_per_minute.min(platform_ceilings.max_requests_per_minute)
        );

        prop_assert!(eff.max_objects_per_fetch <= platform_ceilings.max_objects_per_fetch);
        prop_assert!(eff.max_bytes_per_fetch <= platform_ceilings.max_bytes_per_fetch);
        prop_assert!(eff.max_requests_per_minute <= platform_ceilings.max_requests_per_minute);

        let re_clamped = ShareServingLimits::effective(Some(&eff), &platform_ceilings);
        prop_assert_eq!(re_clamped, eff);
    }

    #[test]
    fn prop_share_limits_validate_precedence(
        max_objects in prop_oneof![Just(0u64), 1u64..=10_000],
        max_bytes in prop_oneof![Just(0u64), 1u64..=1_000_000],
        max_rpm in prop_oneof![Just(0u32), 1u32..=1_000],
    ) {
        let limits = ShareServingLimits {
            max_objects_per_fetch: max_objects,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: max_rpm,
        };
        let expected = if max_objects == 0 {
            Err(LimitsError::Zero("max_objects_per_fetch"))
        } else if max_bytes == 0 {
            Err(LimitsError::Zero("max_bytes_per_fetch"))
        } else if max_rpm == 0 {
            Err(LimitsError::Zero("max_requests_per_minute"))
        } else {
            Ok(())
        };
        let actual = limits.validate();
        prop_assert_eq!(actual, expected);
        if let Err(err) = actual {
            let LimitsError::Zero(field) = err;
            prop_assert_eq!(err.to_string(), format!("{field} must be nonzero"));
        }
    }

    #[test]
    fn prop_owner_limits_validate_precedence(
        max_objects in prop_oneof![Just(0u64), 1u64..=10_000],
        max_bytes in prop_oneof![Just(0u64), 1u64..=1_000_000],
        window_ms in prop_oneof![Just(0u64), 1u64..=120_000],
        max_conc in prop_oneof![Just(0u32), 1u32..=128],
    ) {
        let limits = OwnerAggregateLimits {
            max_objects_per_window: max_objects,
            max_bytes_per_window: max_bytes,
            window_ms,
            max_concurrent_fetches: max_conc,
        };
        let expected = if max_objects == 0 {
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
        let actual = limits.validate();
        prop_assert_eq!(actual, expected);
        if let Err(err) = actual {
            let LimitsError::Zero(field) = err;
            prop_assert_eq!(err.to_string(), format!("{field} must be nonzero"));
        }
    }

    #[test]
    fn prop_plan_fetch_exact_partition_and_oversize_atomicity(
        sizes in prop::collection::vec(0u64..=2048, 0..=48),
        max_objects in 1u64..=12,
        max_bytes in 1u64..=512,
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
            steps += 1;
            prop_assert!(steps <= sizes.len() + 1);
            prop_assert_eq!(page.start, cursor);
            prop_assert_eq!(page.end(), page.start.saturating_add(page.objects));
            prop_assert_eq!(page.is_capped(), !page.is_complete());
            prop_assert_eq!(page.capped_by.is_some(), page.resume_from.is_some());
            prop_assert_eq!(page.is_empty(), page.objects == 0);

            if page.objects > 1 {
                prop_assert!(page.objects <= limits.max_objects_per_fetch);
                prop_assert!(page.bytes <= limits.max_bytes_per_fetch);
            } else if page.objects == 1 {
                let idx = usize::try_from(cursor).ok();
                prop_assert!(idx.is_some());
                if let Some(i) = idx {
                    prop_assert_eq!(page.bytes, sizes[i]);
                }
            }

            total_objects = total_objects.saturating_add(page.objects);
            total_bytes = total_bytes.saturating_add(page.bytes);

            match page.resume_from {
                Some(next) => {
                    prop_assert!(page.objects >= 1);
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

        let expected_objects = u64::try_from(sizes.len()).unwrap_or(u64::MAX);
        let expected_bytes = sizes.iter().copied().fold(0u64, u64::saturating_add);
        prop_assert_eq!(total_objects, expected_objects);
        prop_assert_eq!(total_bytes, expected_bytes);
    }

    #[test]
    fn prop_plan_fetch_objects_over_bytes_tiebreak_and_oob_from(
        first_size in 1u64..=512,
        second_size in 1u64..=512,
        oob_extra in 0u64..=100,
    ) {
        let sizes = [first_size, second_size];
        // Both caps trip on the second object: object cap is 1, byte cap equals first_size.
        let tie_limits = ShareServingLimits {
            max_objects_per_fetch: 1,
            max_bytes_per_fetch: first_size,
            max_requests_per_minute: 60,
        };
        let page = plan_fetch(&sizes, 0, &tie_limits);
        prop_assert_eq!(page.objects, 1);
        prop_assert_eq!(page.bytes, first_size);
        prop_assert_eq!(page.capped_by, Some(FetchCap::Objects));
        prop_assert_eq!(page.resume_from, Some(1));
        prop_assert_eq!(FetchCap::Objects.name(), "objects");
        prop_assert_eq!(FetchCap::Bytes.name(), "bytes");

        // Out-of-bounds `from` yields an empty complete page.
        let oob_from = 2u64.saturating_add(oob_extra);
        let empty = plan_fetch(&sizes, oob_from, &tie_limits);
        prop_assert!(empty.is_empty());
        prop_assert!(empty.is_complete());
        prop_assert!(!empty.is_capped());
        prop_assert_eq!(empty.start, oob_from);
        prop_assert_eq!(empty.end(), oob_from);
        prop_assert_eq!(empty.objects, 0);
        prop_assert_eq!(empty.bytes, 0);
        prop_assert_eq!(empty.capped_by, None);
        prop_assert_eq!(empty.resume_from, None);
    }

    #[test]
    fn prop_rate_limiter_budget_isolation_and_prune(
        max_rpm in 1u32..=12,
        start_ms in 0u64..=1_000_000_000,
        delta_ms in 0u64..RATE_WINDOW_MS,
    ) {
        let limits = ShareServingLimits {
            max_objects_per_fetch: 10,
            max_bytes_per_fetch: 1024,
            max_requests_per_minute: max_rpm,
        };
        let mut limiter = RateLimiter::new();
        prop_assert_eq!(limiter.tracked_windows(), 0);
        prop_assert_eq!(limiter.remaining_requests("share-a", "reader-1", &limits, start_ms), max_rpm);

        for i in 0..max_rpm {
            let res = limiter.check("share-a", "reader-1", &limits, start_ms);
            prop_assert_eq!(res, Ok(()));
            prop_assert_eq!(
                limiter.remaining_requests("share-a", "reader-1", &limits, start_ms),
                max_rpm - i - 1
            );
        }

        let probe_ms = start_ms + delta_ms;
        let refused = limiter.check("share-a", "reader-1", &limits, probe_ms);
        prop_assert_eq!(
            refused,
            Err(ServingRefusal::RateLimited {
                retry_after_ms: RATE_WINDOW_MS - delta_ms,
            })
        );
        prop_assert_eq!(limiter.remaining_requests("share-a", "reader-1", &limits, probe_ms), 0);

        // Distinct reader on same share is unaffected.
        prop_assert_eq!(limiter.remaining_requests("share-a", "reader-2", &limits, probe_ms), max_rpm);
        prop_assert_eq!(limiter.check("share-a", "reader-2", &limits, probe_ms), Ok(()));
        prop_assert_eq!(limiter.tracked_windows(), 2);

        // Pruning after both windows expire drops all state and restores full headroom.
        let after_both = probe_ms + RATE_WINDOW_MS;
        limiter.prune(after_both);
        prop_assert_eq!(limiter.tracked_windows(), 0);
        prop_assert_eq!(limiter.remaining_requests("share-a", "reader-1", &limits, after_both), max_rpm);
        prop_assert_eq!(limiter.check("share-a", "reader-1", &limits, after_both), Ok(()));
    }

    #[test]
    fn prop_owner_aggregate_all_or_nothing_concurrency_and_prune_retention(
        max_objects in 1u64..=100,
        max_bytes in 1u64..=10_000,
        window_ms in 100u64..=60_000,
        max_conc in 1u32..=8,
        charge_obj in 1u64..=100,
        charge_bytes in 1u64..=10_000,
        start_ms in 0u64..=1_000_000,
    ) {
        let limits = OwnerAggregateLimits {
            max_objects_per_window: max_objects,
            max_bytes_per_window: max_bytes,
            window_ms,
            max_concurrent_fetches: max_conc,
        };
        let mut tracker = OwnerAggregateTracker::new(limits);
        prop_assert_eq!(tracker.limits(), &limits);

        let initial_budget = tracker.remaining_budget("owner-1", start_ms);
        prop_assert_eq!(initial_budget, (max_objects, max_bytes));

        let res = tracker.charge("owner-1", charge_obj, charge_bytes, start_ms);
        if charge_obj <= max_objects && charge_bytes <= max_bytes {
            prop_assert_eq!(res, Ok(()));
            prop_assert_eq!(
                tracker.remaining_budget("owner-1", start_ms),
                (max_objects - charge_obj, max_bytes - charge_bytes)
            );
        } else {
            prop_assert_eq!(res, Err(ServingRefusal::OwnerAggregateExceeded));
            prop_assert_eq!(tracker.remaining_budget("owner-1", start_ms), (max_objects, max_bytes));
        }

        // Concurrency ceiling conservation + in-flight retention across prune.
        for i in 0..max_conc {
            prop_assert_eq!(tracker.begin_fetch("owner-1"), Ok(()));
            prop_assert_eq!(tracker.in_flight_count("owner-1"), i + 1);
            prop_assert_eq!(
                tracker.in_flight_count("owner-1") + tracker.remaining_concurrent_fetches("owner-1"),
                max_conc
            );
        }
        prop_assert_eq!(
            tracker.begin_fetch("owner-1"),
            Err(ServingRefusal::OwnerConcurrencyExceeded)
        );

        let expired_ms = start_ms + window_ms;
        tracker.prune(expired_ms);
        // Window entry is retained while owner has in-flight fetches.
        prop_assert_eq!(tracker.tracked_windows(), 1);

        for _ in 0..max_conc {
            tracker.end_fetch("owner-1");
        }
        // Extra end_fetch is a safe no-op.
        tracker.end_fetch("owner-1");
        prop_assert_eq!(tracker.in_flight_count("owner-1"), 0);
        prop_assert_eq!(tracker.remaining_concurrent_fetches("owner-1"), max_conc);

        tracker.prune(expired_ms);
        prop_assert_eq!(tracker.tracked_windows(), 0);
    }

    #[test]
    fn prop_serving_gate_aggregate_refusal_preserves_rate_slot(
        agg_bytes in 10u64..=200,
        oversize_delta in 1u64..=200,
        max_rpm in 1u32..=6,
        now_ms in 0u64..=1_000_000,
    ) {
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 100,
            max_bytes_per_window: agg_bytes,
            window_ms: 60_000,
            max_concurrent_fetches: 4,
        };
        let share_limits = ShareServingLimits {
            max_objects_per_fetch: 10,
            max_bytes_per_fetch: agg_bytes + oversize_delta,
            max_requests_per_minute: max_rpm,
        };
        let mut gate = ServingGate::new(owner_limits);

        // Single object exceeding owner aggregate bytes must fail without consuming a rate slot.
        let too_big = [agg_bytes + oversize_delta];
        let refused = gate.serve_fetch(
            "owner-a",
            "share-a",
            "reader-a",
            &too_big,
            0,
            &share_limits,
            now_ms,
        );
        prop_assert_eq!(refused, Err(ServingRefusal::OwnerAggregateExceeded));
        prop_assert_eq!(
            gate.remaining_requests("share-a", "reader-a", &share_limits, now_ms),
            max_rpm
        );
        prop_assert_eq!(gate.tracked_rate_windows(), 0);
        prop_assert_eq!(gate.owner_remaining_budget("owner-a", now_ms), (100, agg_bytes));

        // Subsequent in-budget fetch succeeds and consumes exactly 1 rate slot.
        let fits = [agg_bytes];
        let served = gate.serve_fetch(
            "owner-a",
            "share-a",
            "reader-a",
            &fits,
            0,
            &share_limits,
            now_ms,
        );
        prop_assert!(served.is_ok());
        prop_assert_eq!(
            gate.remaining_requests("share-a", "reader-a", &share_limits, now_ms),
            max_rpm - 1
        );
        prop_assert_eq!(gate.tracked_rate_windows(), 1);
        prop_assert_eq!(gate.tracked_owner_windows(), 1);
        prop_assert_eq!(gate.owner_remaining_budget("owner-a", now_ms), (99, 0));
    }

    #[test]
    fn prop_wire_types_json_roundtrip_and_deny_unknown_fields(
        share_limits in arb_share_limits(),
        owner_limits in arb_owner_limits(),
        retry_after_ms in any::<u64>(),
        start in 0u64..=1_000,
        objects in 0u64..=100,
        bytes in 0u64..=100_000,
        cap_choice in 0u8..=2,
    ) {
        let share_json = serde_json::to_string(&share_limits);
        prop_assert!(share_json.is_ok());
        if let Ok(json) = share_json {
            let back: Result<ShareServingLimits, _> = serde_json::from_str(&json);
            prop_assert_eq!(back.ok(), Some(share_limits));
        }

        let owner_json = serde_json::to_string(&owner_limits);
        prop_assert!(owner_json.is_ok());
        if let Ok(json) = owner_json {
            let back: Result<OwnerAggregateLimits, _> = serde_json::from_str(&json);
            prop_assert_eq!(back.ok(), Some(owner_limits));
        }

        let (capped_by, resume_from) = match cap_choice {
            0 => (None, None),
            1 => (Some(FetchCap::Objects), Some(start.saturating_add(objects))),
            _ => (Some(FetchCap::Bytes), Some(start.saturating_add(objects))),
        };
        let page = FetchPage {
            start,
            objects,
            bytes,
            capped_by,
            resume_from,
        };
        let page_json = serde_json::to_string(&page);
        prop_assert!(page_json.is_ok());
        if let Ok(json) = page_json {
            let back: Result<FetchPage, _> = serde_json::from_str(&json);
            prop_assert_eq!(back.ok(), Some(page));
        }

        let refusals = [
            ServingRefusal::RateLimited { retry_after_ms },
            ServingRefusal::OwnerAggregateExceeded,
            ServingRefusal::OwnerConcurrencyExceeded,
        ];
        for refusal in refusals {
            let encoded = serde_json::to_string(&refusal);
            prop_assert!(encoded.is_ok());
            if let Ok(json) = encoded {
                let decoded: Result<ServingRefusal, _> = serde_json::from_str(&json);
                prop_assert_eq!(decoded.ok(), Some(refusal));
            }
            match refusal {
                ServingRefusal::RateLimited { retry_after_ms: r } => {
                    prop_assert_eq!(refusal.name(), "rate_limited");
                    prop_assert_eq!(refusal.retry_after_ms(), Some(r));
                    prop_assert!(refusal.is_rate_limited());
                }
                ServingRefusal::OwnerAggregateExceeded => {
                    prop_assert_eq!(refusal.name(), "owner_aggregate_exceeded");
                    prop_assert_eq!(refusal.retry_after_ms(), None);
                    prop_assert!(!refusal.is_rate_limited());
                }
                ServingRefusal::OwnerConcurrencyExceeded => {
                    prop_assert_eq!(refusal.name(), "owner_concurrency_exceeded");
                    prop_assert_eq!(refusal.retry_after_ms(), None);
                    prop_assert!(!refusal.is_rate_limited());
                }
            }
        }

        // Unknown fields must be rejected on deny_unknown_fields wire types.
        let bad_share: Result<ShareServingLimits, _> = serde_json::from_str(
            r#"{"max_objects_per_fetch":1,"max_bytes_per_fetch":1,"max_requests_per_minute":1,"extra":true}"#,
        );
        prop_assert!(bad_share.is_err());

        let bad_owner: Result<OwnerAggregateLimits, _> = serde_json::from_str(
            r#"{"max_objects_per_window":1,"max_bytes_per_window":1,"window_ms":1,"max_concurrent_fetches":1,"extra":1}"#,
        );
        prop_assert!(bad_owner.is_err());

        let bad_page: Result<FetchPage, _> = serde_json::from_str(
            r#"{"start":0,"objects":0,"bytes":0,"capped_by":null,"resume_from":null,"extra":0}"#,
        );
        prop_assert!(bad_page.is_err());

        let bad_refusal: Result<ServingRefusal, _> =
            serde_json::from_str(r#"{"rate_limited":{"retry_after_ms":1,"extra":2}}"#);
        prop_assert!(bad_refusal.is_err());
    }
}
