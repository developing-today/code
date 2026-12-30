//! Property-based tests for `id_sync::receive_budget`.
//!
//! Covers `ReceiveBudget` conservation laws across arbitrary unit sequences,
//! all-or-nothing refusal (leaving both dimensions untouched), object-before-byte
//! precedence when both caps are exceeded, `u64::MAX` non-wrapping boundary
//! behavior, `is_exhausted` equivalence, and `ReceiveHeadroomMetrics` counter
//! accounting and saturation invariants across `ReceivePause` and
//! `FreshnessRefusal`.

use id_caps::revocation_freshness::FreshnessRefusal;
use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
use proptest::prelude::*;

fn arb_freshness_refusal() -> impl Strategy<Value = FreshnessRefusal> {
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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn receive_budget_conservation_and_all_or_nothing_refusal(
        max_objects in 0_u64..=10_000_u64,
        max_bytes in 0_u64..=1_000_000_u64,
        units in prop::collection::vec((0_u64..=2_000_u64, 0_u64..=200_000_u64), 0..=32),
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let mut metrics = ReceiveHeadroomMetrics::new();
        let mut spent_objects = 0_u64;
        let mut spent_bytes = 0_u64;
        let mut obj_pauses = 0_u64;
        let mut byte_pauses = 0_u64;

        for (objs, bytes) in units {
            let before = budget;
            let rem_obj = budget.remaining_objects();
            let rem_bytes = budget.remaining_bytes();
            let res = budget.accept_recorded(objs, bytes, &mut metrics);

            if objs > rem_obj {
                // Object cap takes precedence over byte cap even if both exceed.
                prop_assert_eq!(res, Err(ReceivePause::ObjectLimit));
                prop_assert_eq!(budget, before);
                obj_pauses += 1;
            } else if bytes > rem_bytes {
                prop_assert_eq!(res, Err(ReceivePause::ByteLimit));
                prop_assert_eq!(budget, before);
                byte_pauses += 1;
            } else {
                prop_assert_eq!(res, Ok(()));
                spent_objects += objs;
                spent_bytes += bytes;
            }

            prop_assert_eq!(budget.remaining_objects() + spent_objects, max_objects);
            prop_assert_eq!(budget.remaining_bytes() + spent_bytes, max_bytes);
            prop_assert_eq!(
                budget.is_exhausted(),
                budget.remaining_objects() == 0 || budget.remaining_bytes() == 0
            );
        }

        let snap = metrics.snapshot();
        prop_assert_eq!(snap.receive_pause_count(ReceivePause::ObjectLimit), obj_pauses);
        prop_assert_eq!(snap.receive_pause_count(ReceivePause::ByteLimit), byte_pauses);
        prop_assert_eq!(snap.total_pauses(), obj_pauses + byte_pauses);
    }

    #[test]
    fn receive_budget_extreme_u64_max_never_wraps(
        first_obj in any::<u64>(),
        first_bytes in any::<u64>(),
    ) {
        let mut budget = ReceiveBudget::new(u64::MAX, u64::MAX);
        prop_assert_eq!(budget.accept(first_obj, first_bytes), Ok(()));
        let rem_obj = u64::MAX - first_obj;
        let rem_bytes = u64::MAX - first_bytes;
        prop_assert_eq!(budget.remaining_objects(), rem_obj);
        prop_assert_eq!(budget.remaining_bytes(), rem_bytes);

        if let Some(over_obj) = rem_obj.checked_add(1) {
            let before = budget;
            prop_assert_eq!(budget.accept(over_obj, 0), Err(ReceivePause::ObjectLimit));
            prop_assert_eq!(budget, before);
        }
        if let Some(over_bytes) = rem_bytes.checked_add(1) {
            let before = budget;
            prop_assert_eq!(budget.accept(0, over_bytes), Err(ReceivePause::ByteLimit));
            prop_assert_eq!(budget, before);
        }

        // Exact remaining capacity drains cleanly to (0, 0).
        prop_assert_eq!(budget.accept(rem_obj, rem_bytes), Ok(()));
        prop_assert_eq!(budget, ReceiveBudget::new(0, 0));
        prop_assert!(budget.is_exhausted());
    }

    #[test]
    fn receive_headroom_metrics_freshness_refusal_totals_and_saturation(
        refusals in prop::collection::vec(arb_freshness_refusal(), 0..=40),
        pauses in prop::collection::vec(
            prop_oneof![Just(ReceivePause::ObjectLimit), Just(ReceivePause::ByteLimit)],
            0..=40,
        ),
    ) {
        let mut metrics = ReceiveHeadroomMetrics::new();
        for p in &pauses {
            metrics.record_receive_pause(p);
            prop_assert!(matches!(p.code(), "object_limit" | "byte_limit"));
        }
        for r in &refusals {
            metrics.record_freshness_refusal(r);
        }

        let snap = metrics.snapshot();
        prop_assert_eq!(
            snap.total_pauses(),
            snap.object_limit.saturating_add(snap.byte_limit)
        );
        prop_assert_eq!(
            snap.total_pauses(),
            u64::try_from(pauses.len()).unwrap_or(u64::MAX)
        );
        prop_assert_eq!(
            snap.total_freshness_refusals(),
            u64::try_from(refusals.len()).unwrap_or(u64::MAX)
        );

        let sum_fields = snap
            .policy_view_never_confirmed
            .saturating_add(snap.policy_view_stale)
            .saturating_add(snap.policy_view_confirmed_in_future)
            .saturating_add(snap.policy_view_behind_required)
            .saturating_add(snap.policy_view_diverged);
        prop_assert_eq!(snap.total_freshness_refusals(), sum_fields);

        // Counters saturate at u64::MAX instead of wrapping.
        let mut saturated = ReceiveHeadroomMetrics {
            object_limit: u64::MAX,
            byte_limit: u64::MAX,
            policy_view_never_confirmed: u64::MAX,
            policy_view_stale: u64::MAX,
            policy_view_confirmed_in_future: u64::MAX,
            policy_view_behind_required: u64::MAX,
            policy_view_diverged: u64::MAX,
        };
        saturated.record_receive_pause(&ReceivePause::ObjectLimit);
        saturated.record_receive_pause(&ReceivePause::ByteLimit);
        saturated.record_freshness_refusal(&FreshnessRefusal::NeverConfirmed);
        prop_assert_eq!(saturated.object_limit, u64::MAX);
        prop_assert_eq!(saturated.byte_limit, u64::MAX);
        prop_assert_eq!(saturated.total_pauses(), u64::MAX);
        prop_assert_eq!(saturated.total_freshness_refusals(), u64::MAX);
    }
}
