//! Cross-module property-based tests for `account_charge`, `guest_burn`, and
//! `capacity_honesty` (`id-worlds` audit run `20261224-133346`, pick #2 `[384fbbfbbf07]`).
//!
//! Covers charge-account resolution precedence, world/storage quota conservation
//! (`account_charge`), concurrent guest-burn slot accounting and settlement
//! (`guest_burn`), and sample-order-invariant capacity forecasting (`capacity_honesty`).

use std::sync::Arc;

use id_worlds::account_charge::{
    AccountStorageQuota, AccountWorldQuota, ChargeMode, ChargeResolutionError,
    WorldAccountRegistry, WorldChargeConfig, resolve_charge_account,
};
use id_worlds::capacity_honesty::{
    CAPACITY_REPORT_SCHEMA, CapacityCurve, CapacityDimension, CapacityLevel, CapacitySample,
    ForecastStatus, HonestyThresholds, UnavailableReason, capacity_report, forecast,
};
use id_worlds::guest_burn::GuestBurnBudget;
use proptest::prelude::*;

fn arb_charge_mode() -> impl Strategy<Value = ChargeMode> {
    prop_oneof![Just(ChargeMode::Caller), Just(ChargeMode::Creator)]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `resolve_charge_account` enforces strict precedence: explicit override
    /// account > `ChargeMode::Creator` (failing closed with `CreatorNotRecorded`
    /// when `creator` is absent) > `ChargeMode::Caller` (defaulting to `world`).
    #[test]
    fn prop_charge_account_resolution_precedence_and_registry(
        world in "[a-z]{2,10}",
        override_acct in prop::option::of("[a-z]{2,10}"),
        mode in arb_charge_mode(),
        creator in prop::option::of("[a-z]{2,10}"),
        caller in prop::option::of("[a-z]{2,10}"),
    ) {
        let cfg = WorldChargeConfig {
            account: override_acct.clone(),
            mode,
        };
        let mut reg = WorldAccountRegistry::new();
        prop_assert!(reg.is_empty());
        reg.insert(world.clone(), cfg.clone());
        prop_assert_eq!(reg.len(), 1);
        prop_assert_eq!(reg.config_for(&world), Some(&cfg));
        prop_assert_eq!(reg.account_for(&world), override_acct.as_deref());

        let resolved = resolve_charge_account(
            &world,
            &cfg,
            creator.as_deref(),
            caller.as_deref(),
        );
        match (&override_acct, mode, &creator, &caller) {
            (Some(acct), _, _, _) => {
                let got = resolved
                    .map_err(|err| TestCaseError::fail(format!("unexpected err: {err}")))?;
                prop_assert_eq!(got, acct.as_str());
            }
            (None, ChargeMode::Creator, Some(cr), _) => {
                let got = resolved
                    .map_err(|err| TestCaseError::fail(format!("unexpected err: {err}")))?;
                prop_assert_eq!(got, cr.as_str());
            }
            (None, ChargeMode::Creator, None, _) => {
                prop_assert!(matches!(
                    resolved,
                    Err(ChargeResolutionError::CreatorNotRecorded { .. })
                ), "expected Err(ChargeResolutionError::CreatorNotRecorded)");
            }
            (None, ChargeMode::Caller, _, Some(ca)) => {
                let got = resolved
                    .map_err(|err| TestCaseError::fail(format!("unexpected err: {err}")))?;
                prop_assert_eq!(got, ca.as_str());
            }
            (None, ChargeMode::Caller, _, None) => {
                let got = resolved
                    .map_err(|err| TestCaseError::fail(format!("unexpected err: {err}")))?;
                prop_assert_eq!(got, world.as_str());
            }
        }
    }

    /// `AccountWorldQuota` and `AccountStorageQuota` conserve capacity across
    /// acquires/charges and releases, keep idempotent re-acquires free, and
    /// refuse attempts that would exceed the configured cap.
    #[test]
    fn prop_account_world_and_storage_quota_conservation(
        max_worlds in 1u32..=6,
        attempted_worlds in 1u32..=10,
        max_bytes in 64u64..=4096,
        chunk_a in 1u64..=2048,
        chunk_b in 1u64..=2048,
    ) {
        let mut wq = AccountWorldQuota::new(max_worlds);
        prop_assert_eq!(wq.max_worlds(), max_worlds);

        let mut acquired = Vec::new();
        for idx in 0..attempted_worlds {
            let name = format!("w-{idx}");
            let res = wq.try_acquire("acct-a", &name);
            if (acquired.len() as u32) < max_worlds {
                prop_assert_eq!(res, Ok(true));
                // Idempotent re-acquire of already-held world succeeds with Ok(false).
                prop_assert_eq!(wq.try_acquire("acct-a", &name), Ok(false));
                acquired.push(name);
            } else {
                prop_assert!(res.is_err());
            }
        }
        prop_assert_eq!(wq.held_by("acct-a"), acquired.len() as u32);
        prop_assert_eq!(
            wq.remaining_for("acct-a"),
            Some(max_worlds.saturating_sub(acquired.len() as u32))
        );
        prop_assert_eq!(wq.total_held(), acquired.len());

        for name in &acquired {
            wq.release("acct-a", name);
        }
        prop_assert_eq!(wq.held_by("acct-a"), 0);
        prop_assert_eq!(wq.total_held(), 0);

        let mut sq = AccountStorageQuota::new(max_bytes);
        prop_assert_eq!(sq.max_bytes(), max_bytes);
        let r1 = sq.try_charge("acct-a", chunk_a);
        let mut expected_charged = 0u64;
        if chunk_a <= max_bytes {
            prop_assert!(r1.is_ok());
            expected_charged = chunk_a;
        } else {
            prop_assert!(r1.is_err());
        }
        let r2 = sq.try_charge("acct-a", chunk_b);
        if expected_charged.saturating_add(chunk_b) <= max_bytes {
            prop_assert!(r2.is_ok());
            expected_charged = expected_charged.saturating_add(chunk_b);
        } else {
            prop_assert!(r2.is_err());
        }
        prop_assert_eq!(sq.charged_by("acct-a"), expected_charged);
        prop_assert_eq!(sq.total_charged_bytes(), expected_charged);
        prop_assert_eq!(
            sq.remaining_bytes_for("acct-a"),
            Some(max_bytes.saturating_sub(expected_charged))
        );
        sq.release("acct-a", expected_charged.saturating_add(100));
        prop_assert_eq!(sq.charged_by("acct-a"), 0);
    }

    /// `GuestBurnBudget` conserves concurrency slots, bounds utilization to
    /// `0..=1000` permille, tracks settled fuel accurately across permits, and
    /// honors dynamic per-account bound updates.
    #[test]
    fn prop_guest_burn_budget_slot_conservation_and_settlement(
        max_concurrent in 1usize..=6,
        held_count in 1usize..=6,
        fuel_allowance in 10u64..=10_000,
        fuel_spent in 0u64..=10_000,
        acct_bound in prop::option::of(1usize..=4),
    ) {
        let active_target = held_count.min(max_concurrent);
        let budget = Arc::new(GuestBurnBudget::new(max_concurrent));
        prop_assert_eq!(budget.max_concurrent(), max_concurrent);
        budget.set_account_bound(acct_bound);
        prop_assert_eq!(budget.account_bound(), acct_bound);

        let mut permits = Vec::with_capacity(active_target);
        for idx in 0..active_target {
            let key = format!("world-{idx}");
            permits.push(budget.acquire(&key, fuel_allowance));
        }

        let snap_busy = budget.snapshot();
        prop_assert_eq!(snap_busy.available_slots(), max_concurrent - active_target);
        prop_assert_eq!(snap_busy.is_saturated(), active_target == max_concurrent);
        prop_assert!(snap_busy.utilization_permille() <= 1000);
        prop_assert_eq!(snap_busy.total_admitted(), active_target as u64);

        let per_permit_fuel = fuel_spent.min(fuel_allowance);
        for permit in permits {
            permit.settle(per_permit_fuel);
        }

        let snap_idle = budget.snapshot();
        prop_assert_eq!(snap_idle.available_slots(), max_concurrent);
        prop_assert!(!snap_idle.is_saturated());
        prop_assert_eq!(snap_idle.utilization_permille(), 0);
        prop_assert_eq!(
            snap_idle.total_settled_fuel(),
            per_permit_fuel.saturating_mul(active_target as u64)
        );
    }

    /// `capacity_honesty::forecast` is invariant to sample order, reports
    /// `NoCap` when `cap == 0`, enforces `remaining == cap.saturating_sub(current)`,
    /// and `capacity_report` stamps `CAPACITY_REPORT_SCHEMA` with consistent
    /// `most_urgent()` / `highest_level()` semantics.
    #[test]
    fn prop_capacity_honesty_order_invariance_and_report_urgency(
        cap in 1u64..=10_000,
        raw_samples in prop::collection::vec((0u64..=1_800, 0u64..=12_000), 1..=6),
        now_unix in 200_000u64..=400_000,
        storage_val in 0u64..=2_000,
    ) {
        let thresholds = HonestyThresholds::default();
        let samples: Vec<CapacitySample> = raw_samples
            .into_iter()
            .map(|(age, value)| CapacitySample {
                at_unix: now_unix.saturating_sub(age),
                value,
            })
            .collect();
        let mut reversed = samples.clone();
        reversed.reverse();

        let curve_a = CapacityCurve {
            dimension: CapacityDimension::Members,
            cap,
            samples: samples.clone(),
        };
        let curve_b = CapacityCurve {
            dimension: CapacityDimension::Members,
            cap,
            samples: reversed,
        };
        let fa = forecast(&curve_a, now_unix, &thresholds);
        let fb = forecast(&curve_b, now_unix, &thresholds);
        prop_assert_eq!(&fa, &fb);

        if let ForecastStatus::Measured(measured) = &fa.status {
            prop_assert_eq!(measured.remaining, cap.saturating_sub(measured.current));
            if measured.current >= cap {
                prop_assert_eq!(measured.level, CapacityLevel::AtCap);
                prop_assert_eq!(measured.eta_secs, Some(0));
            }
        } else {
            return Err(TestCaseError::fail("expected Measured forecast for fresh samples"));
        }

        let no_cap_curve = CapacityCurve {
            dimension: CapacityDimension::Fuel,
            cap: 0,
            samples,
        };
        let no_cap = forecast(&no_cap_curve, now_unix, &thresholds);
        prop_assert!(matches!(
            no_cap.status,
            ForecastStatus::Unavailable {
                reason: UnavailableReason::NoCap,
                ..
            }
        ), "expected ForecastStatus::Unavailable");

        let storage_curve = CapacityCurve {
            dimension: CapacityDimension::StorageBytes,
            cap: 1_000,
            samples: vec![CapacitySample {
                at_unix: now_unix,
                value: storage_val,
            }],
        };
        let report = capacity_report(&[curve_a, storage_curve, no_cap_curve], now_unix, &thresholds);
        prop_assert_eq!(report.schema.as_str(), CAPACITY_REPORT_SCHEMA);
        prop_assert!(report.has_unavailable());
        prop_assert_eq!(report.most_urgent().and_then(|d| d.level()), report.highest_level());
    }
}
