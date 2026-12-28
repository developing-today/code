//! Cross-module property-based tests for `world_limits` x `metering_schedule`
//! (`id-caps` audit run `2026-12-26T11:01:52Z`).
//!
//! Verifies [`id_caps::world_limits::WorldMemoryBudget`] charge/release/high-water
//! conservation and [`id_caps::metering_schedule`] pricing, schedule-history
//! monotonicity, calibration drift checks, and per-tick `FunctionMeter` limits.

use id_caps::metering_schedule::{
    FunctionClass, FunctionMeter, HostUnits, MeterLimits, MeteringError, MeteringSchedule,
    ScheduleHistory, WorkDimension, WorkSample, route,
};
use id_caps::world_limits::{
    JOURNAL_ENTRY_OVERHEAD_BYTES, WorldMemoryBudget, journal_entry_charge,
};
use proptest::prelude::*;

fn arb_dimension() -> impl Strategy<Value = WorkDimension> {
    prop_oneof![
        Just(WorkDimension::RowsVisited),
        Just(WorkDimension::BytesHashed),
        Just(WorkDimension::FramesDecoded),
        Just(WorkDimension::BytesRead),
        Just(WorkDimension::BytesWritten),
    ]
}

proptest! {
    #[test]
    fn world_memory_budget_charge_release_conserves_bounds_and_high_water(
        limit in 0u64..=100_000u64,
        ops in prop::collection::vec((any::<bool>(), 0u64..=25_000u64), 1..40),
    ) {
        let mut budget = WorldMemoryBudget::new(limit);
        let mut expected_charged = 0u64;
        let mut expected_high_water = 0u64;
        let mut expected_refusals = 0u64;

        for (is_charge, amount) in ops {
            if is_charge {
                let res = budget.try_charge(amount);
                if expected_charged.saturating_add(amount) <= limit && expected_charged.checked_add(amount).is_some() {
                    prop_assert_eq!(res, Ok(()));
                    expected_charged += amount;
                    expected_high_water = expected_high_water.max(expected_charged);
                } else {
                    let Err(refusal) = res else {
                        return Err(TestCaseError::fail("over-limit charge must be refused"));
                    };
                    expected_refusals += 1;
                    prop_assert_eq!(refusal.limit_bytes, limit);
                    prop_assert_eq!(refusal.charged_bytes, expected_charged);
                    prop_assert_eq!(refusal.requested_bytes, amount);
                    prop_assert_eq!(
                        refusal.deficit_bytes(),
                        expected_charged.saturating_add(amount).saturating_sub(limit)
                    );
                }
            } else {
                budget.release(amount);
                expected_charged = expected_charged.saturating_sub(amount);
            }

            prop_assert_eq!(budget.charged_bytes(), expected_charged);
            prop_assert_eq!(budget.high_water_bytes(), expected_high_water);
            prop_assert_eq!(budget.refusal_count(), expected_refusals);
            prop_assert_eq!(budget.remaining_bytes(), limit.saturating_sub(expected_charged));
            prop_assert!(budget.utilization_bps() <= 10_000);
            prop_assert!(budget.high_water_bps() <= 10_000);
            prop_assert!(budget.high_water_bps() >= budget.utilization_bps());
        }
    }

    #[test]
    fn journal_entry_charge_is_monotonic_and_includes_overhead(
        a in 0usize..=65_536usize,
        b in 0usize..=65_536usize,
    ) {
        let ca = journal_entry_charge(a);
        let cb = journal_entry_charge(b);
        prop_assert!(ca >= JOURNAL_ENTRY_OVERHEAD_BYTES);
        prop_assert_eq!(ca, (a as u64).saturating_add(JOURNAL_ENTRY_OVERHEAD_BYTES));
        if a <= b {
            prop_assert!(ca <= cb);
        } else {
            prop_assert!(ca >= cb);
        }
    }

    #[test]
    fn metering_schedule_prices_linearly_and_history_requires_increasing_versions(
        dim in arb_dimension(),
        rate in 1u64..=1_000u64,
        units in 0u64..=10_000u64,
        v1 in 1u32..=100u32,
        v_delta in 1u32..=50u32,
    ) {
        prop_assert_eq!(WorkDimension::from_name(dim.name()), Some(dim));
        prop_assert_eq!(WorkDimension::from_name("unknown_dim_xyz"), None);

        let s1 = MeteringSchedule::new(v1).with_rate("store", dim, rate);
        let sample = WorkSample::new("store", [(dim, units)]);
        let Ok(priced) = s1.price(&sample) else {
            return Err(TestCaseError::fail("known provider and rate must price cleanly"));
        };
        prop_assert_eq!(priced.version, v1);
        // Rates are milli-units per unit of work; pricing rounds the
        // milli-unit total up to whole host units (metering_schedule.rs price()).
        prop_assert_eq!(priced.units, HostUnits((units * rate).div_ceil(1000)));

        let mut history = ScheduleHistory::new();
        prop_assert_eq!(history.publish(s1.clone()), Ok(()));
        // Re-publishing same or lower version must fail closed.
        prop_assert!(matches!(
            history.publish(MeteringSchedule::new(v1)),
            Err(MeteringError::VersionNotNewer { .. })
        ), "expected Err(MeteringError::VersionNotNewer)");

        let v2 = v1.saturating_add(v_delta);
        let s2 = MeteringSchedule::new(v2).with_rate("store", dim, rate.saturating_add(1));
        prop_assert_eq!(history.publish(s2), Ok(()));
        prop_assert_eq!(history.current().map(MeteringSchedule::version), Some(v2));

        // Repricing at v1 matches original s1 price.
        let Ok(repriced) = history.reprice(v1, &sample) else {
            return Err(TestCaseError::fail("reprice at archived v1 must succeed"));
        };
        prop_assert_eq!(repriced, priced);
    }

    #[test]
    fn function_meter_enforces_burst_and_routes_records_by_class(
        burst in 10u64..=200u64,
        cost in 1u64..=80u64,
        tick in 1u64..=100u64,
    ) {
        // 1000 milli-units per unit prices each unit of work at exactly
        // one host unit, so the burst accounting below tracks `cost` 1:1.
        let schedule = MeteringSchedule::new(1).with_rate("store", WorkDimension::RowsVisited, 1000);
        let sample = WorkSample::new("store", [(WorkDimension::RowsVisited, cost)]);
        let Ok(priced) = schedule.price(&sample) else {
            return Err(TestCaseError::fail("pricing failed"));
        };

        let mut meter = FunctionMeter::new();
        meter.set(
            "fn_a",
            FunctionClass::Guest,
            MeterLimits {
                burst,
                refill_per_tick: 0,
                tick_ceiling: burst,
            },
            tick,
        );

        let mut records = Vec::new();
        let mut remaining = burst;
        // Each charge lands on its own tick: the per-tick ceiling caps a
        // single tick's total spend, so five charges at one tick would be
        // ceiling-bound rather than burst-bound (metering_schedule.rs charge()).
        for i in 0..5u64 {
            let rec = meter.charge("fn_a", priced, tick + i);
            if cost <= remaining {
                prop_assert!(rec.refused.is_none());
                remaining -= cost;
            } else {
                prop_assert!(rec.refused.is_some());
            }
            records.push(rec);
        }
        prop_assert_eq!(meter.available("fn_a", tick + 4), Some(remaining));

        let routed = route(records);
        prop_assert_eq!(routed.get(&FunctionClass::Guest).map(Vec::len), Some(5));
    }
}
