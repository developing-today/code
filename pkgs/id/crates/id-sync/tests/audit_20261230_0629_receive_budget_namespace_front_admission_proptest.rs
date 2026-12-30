//! Property-based tests for `receive_budget`, `namespace_front`, and `admission`
//! (`id-sync` crate audit, Refs #4406, Refs #25105).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::revocation_freshness::FreshnessRefusal;
use id_sync::admission::SYNC_DOMAIN;
use id_sync::namespace_front::{Answer, Fetched, Lookup, ResolverFront, name_key};
use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
use proptest::prelude::*;

fn arb_pause() -> impl Strategy<Value = ReceivePause> {
    prop_oneof![
        Just(ReceivePause::ObjectLimit),
        Just(ReceivePause::ByteLimit),
    ]
}

fn arb_refusal() -> impl Strategy<Value = FreshnessRefusal> {
    prop_oneof![
        Just(FreshnessRefusal::NeverConfirmed),
        (any::<u64>(), any::<u64>()).prop_map(|(age_secs, max_age_secs)| {
            FreshnessRefusal::Stale {
                age_secs,
                max_age_secs,
            }
        }),
        (any::<u64>(), any::<u64>()).prop_map(|(confirmed_at, now)| {
            FreshnessRefusal::ConfirmedInFuture { confirmed_at, now }
        }),
        Just(FreshnessRefusal::Behind {
            missing: Vec::new(),
            lagging: Vec::new(),
        }),
        Just(FreshnessRefusal::Diverged { inputs: Vec::new() }),
    ]
}

#[test]
fn receive_pause_and_admission_constants_are_stable() {
    assert_eq!(ReceivePause::ObjectLimit.code(), "object_limit");
    assert_eq!(ReceivePause::ByteLimit.code(), "byte_limit");
    assert_eq!(SYNC_DOMAIN, "id/sync");
}

#[test]
fn receive_headroom_metrics_saturate_at_u64_max() {
    let mut metrics = ReceiveHeadroomMetrics {
        object_limit: u64::MAX,
        byte_limit: u64::MAX,
        policy_view_never_confirmed: u64::MAX,
        policy_view_stale: 0,
        policy_view_confirmed_in_future: 0,
        policy_view_behind_required: 0,
        policy_view_diverged: 0,
    };
    metrics.record_receive_pause(&ReceivePause::ObjectLimit);
    metrics.record_receive_pause(&ReceivePause::ByteLimit);
    metrics.record_freshness_refusal(&FreshnessRefusal::NeverConfirmed);

    assert_eq!(metrics.object_limit, u64::MAX);
    assert_eq!(metrics.byte_limit, u64::MAX);
    assert_eq!(metrics.policy_view_never_confirmed, u64::MAX);
    assert_eq!(metrics.total_pauses(), u64::MAX);
    assert_eq!(metrics.total_freshness_refusals(), u64::MAX);
    assert_eq!(metrics.total_events(), u64::MAX);
    assert!(metrics.has_recorded_events());
    assert!(metrics.has_refusals());

    metrics.reset();
    assert_eq!(metrics, ReceiveHeadroomMetrics::new());
    assert!(!metrics.has_recorded_events());
    assert!(!metrics.has_refusals());
}

proptest! {
    #[test]
    fn receive_budget_check_accept_and_replenish_invariants(
        max_objects in any::<u64>(),
        max_bytes in any::<u64>(),
        req_objects in any::<u64>(),
        req_bytes in any::<u64>(),
        add_objects in any::<u64>(),
        add_bytes in any::<u64>(),
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        prop_assert_eq!(budget.remaining_objects(), max_objects);
        prop_assert_eq!(budget.remaining_bytes(), max_bytes);
        prop_assert_eq!(budget.is_exhausted(), max_objects == 0 || max_bytes == 0);

        let expected = if req_objects > max_objects {
            Err(ReceivePause::ObjectLimit)
        } else if req_bytes > max_bytes {
            Err(ReceivePause::ByteLimit)
        } else {
            Ok(())
        };

        prop_assert_eq!(budget.can_accept(req_objects, req_bytes), expected.is_ok());
        prop_assert_eq!(budget.check(req_objects, req_bytes), expected);

        let result = budget.accept(req_objects, req_bytes);
        prop_assert_eq!(result, expected);

        if expected.is_ok() {
            prop_assert_eq!(budget.remaining_objects(), max_objects - req_objects);
            prop_assert_eq!(budget.remaining_bytes(), max_bytes - req_bytes);
        } else {
            prop_assert_eq!(budget.remaining_objects(), max_objects);
            prop_assert_eq!(budget.remaining_bytes(), max_bytes);
        }

        let before_obj = budget.remaining_objects();
        let before_bytes = budget.remaining_bytes();
        budget.replenish(add_objects, add_bytes);
        prop_assert_eq!(budget.remaining_objects(), before_obj.saturating_add(add_objects));
        prop_assert_eq!(budget.remaining_bytes(), before_bytes.saturating_add(add_bytes));
    }

    #[test]
    fn receive_headroom_metrics_counts_all_events_accurately(
        pauses in prop::collection::vec(arb_pause(), 0..40),
        refusals in prop::collection::vec(arb_refusal(), 0..40),
    ) {
        let mut metrics = ReceiveHeadroomMetrics::new();
        let budget = ReceiveBudget::new(10, 1024);
        let mut expected_obj = 0u64;
        let mut expected_bytes = 0u64;

        for (idx, pause) in pauses.iter().enumerate() {
            if idx % 2 == 0 {
                metrics.record_receive_pause(pause);
            } else {
                metrics.record_receive_pause_with_headroom(pause, &budget);
            }
            match pause {
                ReceivePause::ObjectLimit => expected_obj += 1,
                ReceivePause::ByteLimit => expected_bytes += 1,
            }
        }

        let mut expected_never = 0u64;
        let mut expected_stale = 0u64;
        let mut expected_future = 0u64;
        let mut expected_behind = 0u64;
        let mut expected_diverged = 0u64;

        for refusal in &refusals {
            metrics.record_freshness_refusal(refusal);
            match refusal {
                FreshnessRefusal::NeverConfirmed => expected_never += 1,
                FreshnessRefusal::Stale { .. } => expected_stale += 1,
                FreshnessRefusal::ConfirmedInFuture { .. } => expected_future += 1,
                FreshnessRefusal::Behind { .. } => expected_behind += 1,
                FreshnessRefusal::Diverged { .. } => expected_diverged += 1,
            }
        }

        prop_assert_eq!(metrics.receive_pause_count(ReceivePause::ObjectLimit), expected_obj);
        prop_assert_eq!(metrics.receive_pause_count(ReceivePause::ByteLimit), expected_bytes);
        prop_assert_eq!(metrics.policy_view_never_confirmed, expected_never);
        prop_assert_eq!(metrics.policy_view_stale, expected_stale);
        prop_assert_eq!(metrics.policy_view_confirmed_in_future, expected_future);
        prop_assert_eq!(metrics.policy_view_behind_required, expected_behind);
        prop_assert_eq!(metrics.policy_view_diverged, expected_diverged);
        prop_assert_eq!(
            metrics.freshness_refusal_count(&FreshnessRefusal::NeverConfirmed),
            expected_never
        );
        prop_assert_eq!(metrics.total_pauses(), expected_obj + expected_bytes);
        prop_assert_eq!(
            metrics.total_freshness_refusals(),
            expected_never + expected_stale + expected_future + expected_behind + expected_diverged
        );
        prop_assert_eq!(
            metrics.total_events(),
            metrics.total_pauses() + metrics.total_freshness_refusals()
        );
        prop_assert_eq!(metrics.has_recorded_events(), metrics.total_events() > 0);
        prop_assert_eq!(metrics.has_refusals(), metrics.has_recorded_events());
        prop_assert_eq!(metrics.snapshot(), metrics);
    }

    #[test]
    fn namespace_front_singleflight_refresh_ahead_and_offline(
        requester in any::<[u8; 32]>(),
        raw_name in prop::collection::vec(any::<u8>(), 1..32),
        value in any::<u64>(),
        waiter_count in 0usize..8,
        now in 1_000u64..100_000_000u64,
        ttl_ms in 10_000u64..1_000_000u64,
    ) {
        let key = name_key(&raw_name);
        prop_assert_eq!(key, name_key(&raw_name));

        let mut front: ResolverFront<u64> = ResolverFront::new(requester, 8);
        prop_assert_eq!(front.bindings(), 0);
        prop_assert_eq!(front.in_flight(), 0);
        prop_assert_eq!(front.refresh_due(&key), None);

        // Cold lookup leads a singleflight.
        prop_assert_eq!(front.lookup(&key, now), Lookup::Fetch { serve: None });
        prop_assert_eq!(front.in_flight(), 1);

        let mut expected_waiters = Vec::with_capacity(waiter_count);
        for _ in 0..waiter_count {
            match front.lookup(&key, now) {
                Lookup::Wait { waiter, serve: None } => expected_waiters.push(waiter),
                other => {
                    return Err(TestCaseError::fail(format!(
                        "expected Lookup::Wait with serve: None, got {other:?}"
                    )));
                }
            }
        }

        let completion = front.complete(&key, Fetched::Found { value, ttl_ms }, now);
        prop_assert_eq!(completion.answer, Answer::Found(value));
        prop_assert_eq!(completion.waiters, expected_waiters);
        prop_assert_eq!(front.in_flight(), 0);
        prop_assert_eq!(front.bindings(), 1);

        let due = match front.refresh_due(&key) {
            Some(ts) => ts,
            None => return Err(TestCaseError::fail("expected refresh_due after Found")),
        };
        prop_assert!(due >= now);
        prop_assert!(due <= now.saturating_add(ttl_ms));

        if due > now {
            prop_assert_eq!(front.lookup(&key, now), Lookup::Fresh(value));
        }

        // At refresh_due (when still within lease), lookup triggers refresh-ahead with serve: Some(value).
        if due < now.saturating_add(ttl_ms) {
            prop_assert_eq!(front.lookup(&key, due), Lookup::Fetch { serve: Some(value) });
            let offline = front.complete(&key, Fetched::Unavailable, due);
            match offline.answer {
                Answer::Offline(ans) => prop_assert_eq!(ans.value, value),
                other => {
                    return Err(TestCaseError::fail(format!(
                        "expected Answer::Offline when cached binding exists, got {other:?}"
                    )));
                }
            }
        }
    }

    #[test]
    fn namespace_front_capacity_bound_and_negative_cache(
        requester in any::<[u8; 32]>(),
        max_bindings in 0usize..6,
        entry_count in 1usize..14,
        base_now in 10_000u64..1_000_000u64,
    ) {
        let cap = max_bindings.max(1);
        let mut front: ResolverFront<usize> = ResolverFront::new(requester, max_bindings);

        for idx in 0..entry_count {
            let key = name_key(&idx.to_le_bytes());
            let ts = base_now.saturating_add((idx as u64).saturating_mul(100));
            let _ = front.lookup(&key, ts);
            let _ = front.complete(&key, Fetched::Found { value: idx, ttl_ms: 60_000 }, ts);
            prop_assert!(front.bindings() <= cap);
        }

        // Negative cache entry returns Lookup::Absent within its lease.
        let missing_key = name_key(b"definitely-missing-name");
        let t0 = base_now.saturating_add(2_000);
        prop_assert_eq!(front.lookup(&missing_key, t0), Lookup::Fetch { serve: None });
        let nf = front.complete(&missing_key, Fetched::NotFound { ttl_ms: 30_000 }, t0);
        prop_assert_eq!(nf.answer, Answer::NotFound);
        prop_assert_eq!(front.lookup(&missing_key, t0.saturating_add(5_000)), Lookup::Absent);
        prop_assert_eq!(front.in_flight(), 0);
    }
}
