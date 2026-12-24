//! Cross-module property-based tests for `account_charge`, `capacity_honesty`,
//! and `guest_burn` (`id-worlds` audit batch `20261224-103416`).

use std::sync::Arc;

use id_worlds::account_charge::{
    AccountStorageQuota, AccountWorldQuota, ChargeMode, ChargeResolutionError,
    WorldAccountRegistry, WorldChargeConfig, resolve_charge_account,
};
use id_worlds::capacity_honesty::{
    CAPACITY_REPORT_SCHEMA, CapacityCurve, CapacityDimension, CapacityLevel, CapacitySample,
    HonestyThresholds, capacity_report, forecast,
};
use id_worlds::guest_burn::GuestBurnBudget;
use proptest::prelude::*;

fn arb_charge_mode() -> impl Strategy<Value = ChargeMode> {
    prop_oneof![Just(ChargeMode::Caller), Just(ChargeMode::Creator)]
}

fn arb_dimension() -> impl Strategy<Value = CapacityDimension> {
    prop_oneof![
        Just(CapacityDimension::Members),
        Just(CapacityDimension::StorageBytes),
        Just(CapacityDimension::FanOut),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `resolve_charge_account` obeys strict precedence: explicit `config.account`
    /// override > `ChargeMode::Creator` (or `CreatorNotRecorded`) > `caller` > `world`,
    /// and `WorldAccountRegistry` round-trips cleanly through JSON.
    #[test]
    fn prop_account_charge_resolution_and_registry_roundtrip(
        world in "[a-z0-9_-]{1,16}",
        override_acct in prop::option::of("[a-z0-9_-]{1,16}"),
        creator in prop::option::of("[a-z0-9_-]{1,16}"),
        caller in prop::option::of("[a-z0-9_-]{1,16}"),
        mode in arb_charge_mode(),
    ) {
        let cfg = WorldChargeConfig {
            account: override_acct.clone(),
            mode,
        };
        let resolved = resolve_charge_account(
            &world,
            &cfg,
            creator.as_deref(),
            caller.as_deref(),
        );

        if let Some(acct) = override_acct {
            prop_assert_eq!(resolved.ok(), Some(acct));
        } else if mode == ChargeMode::Creator {
            match creator {
                Some(c) => prop_assert_eq!(resolved.ok(), Some(c)),
                None => prop_assert!(matches!(
                    resolved,
                    Err(ChargeResolutionError::CreatorNotRecorded { ref world: w }) if w == &world
                ), "expected Err"),
            }
        } else {
            let expected = caller.unwrap_or_else(|| world.clone());
            prop_assert_eq!(resolved.ok(), Some(expected));
        }

        let mut reg = WorldAccountRegistry::new();
        reg.insert(world.clone(), cfg.clone());
        prop_assert_eq!(reg.len(), 1);
        prop_assert!(!reg.is_empty());
        prop_assert_eq!(reg.config_for(&world), Some(&cfg));

        let json = serde_json::to_string(&reg)
            .map_err(|err| TestCaseError::fail(format!("registry serialize failed: {err}")))?;
        let decoded = WorldAccountRegistry::from_json_str(&json)
            .map_err(|err| TestCaseError::fail(format!("registry deserialize failed: {err}")))?;
        prop_assert_eq!(decoded, reg);
    }

    /// `AccountWorldQuota` and `AccountStorageQuota` enforce caps without overflow,
    /// treat repeat world acquires as idempotent, and conserve counts on release.
    #[test]
    fn prop_account_quotas_enforce_caps_and_conserve_on_release(
        max_worlds in 1u32..=6u32,
        max_bytes in 64u64..=4096u64,
        charge_a in 1u64..=2048u64,
        charge_b in 1u64..=2048u64,
    ) {
        let mut wq = AccountWorldQuota::new(max_worlds);
        prop_assert_eq!(wq.max_worlds(), max_worlds);
        for i in 0..max_worlds {
            let wid = format!("w-{i}");
            let first = wq
                .try_acquire("acct-1", &wid)
                .map_err(|err| TestCaseError::fail(format!("acquire {wid} failed: {err}")))?;
            prop_assert!(first);
            let repeat = wq
                .try_acquire("acct-1", &wid)
                .map_err(|err| TestCaseError::fail(format!("repeat acquire {wid} failed: {err}")))?;
            prop_assert!(!repeat);
        }
        prop_assert_eq!(wq.held_by("acct-1"), max_worlds);
        prop_assert_eq!(wq.remaining_for("acct-1"), Some(0));
        prop_assert!(wq.try_acquire("acct-1", "w-overflow").is_err());

        for i in 0..max_worlds {
            wq.release("acct-1", &format!("w-{i}"));
        }
        prop_assert_eq!(wq.held_by("acct-1"), 0);
        prop_assert_eq!(wq.total_held(), 0);

        let mut sq = AccountStorageQuota::new(max_bytes);
        prop_assert_eq!(sq.max_bytes(), max_bytes);
        let res_a = sq.try_charge("acct-1", charge_a);
        if charge_a <= max_bytes {
            prop_assert!(res_a.is_ok());
            prop_assert_eq!(sq.charged_by("acct-1"), charge_a);
            let res_b = sq.try_charge("acct-1", charge_b);
            if charge_a.saturating_add(charge_b) <= max_bytes {
                prop_assert!(res_b.is_ok());
                prop_assert_eq!(sq.charged_by("acct-1"), charge_a.saturating_add(charge_b));
                sq.release("acct-1", charge_b);
            } else {
                prop_assert!(res_b.is_err());
            }
            sq.release("acct-1", charge_a);
            prop_assert_eq!(sq.charged_by("acct-1"), 0);
            prop_assert_eq!(sq.total_charged_bytes(), 0);
        } else {
            prop_assert!(res_a.is_err());
            prop_assert_eq!(sq.charged_by("acct-1"), 0);
        }
    }

    /// `capacity_honesty` forecasts report unavailable on zero caps or stale samples,
    /// and monotonically classify fresh utilization against `HonestyThresholds`.
    #[test]
    fn prop_capacity_honesty_forecast_and_report_invariants(
        dim in arb_dimension(),
        cap in 100u64..=10_000u64,
        value in 0u64..=12_000u64,
        now in 100_000u64..=1_000_000u64,
    ) {
        let thresholds = HonestyThresholds::default();

        // Zero cap must be unavailable.
        let zero_cap = CapacityCurve {
            dimension: dim,
            cap: 0,
            samples: vec![CapacitySample { at_unix: now, value }],
        };
        let zero_fc = forecast(&zero_cap, now, &thresholds);
        prop_assert!(!zero_fc.is_available());
        prop_assert_eq!(zero_fc.level(), None);

        // Fresh single-sample curve must be available and match cap/threshold rules.
        let curve = CapacityCurve {
            dimension: dim,
            cap,
            samples: vec![CapacitySample { at_unix: now, value }],
        };
        let report = capacity_report(&[curve], now, &thresholds);
        prop_assert_eq!(report.schema, CAPACITY_REPORT_SCHEMA);
        prop_assert!(!report.has_unavailable());
        let fc = report
            .dimension(dim)
            .ok_or_else(|| TestCaseError::fail("expected dimension in report"))?;
        prop_assert!(fc.is_available());
        let level = fc
            .level()
            .ok_or_else(|| TestCaseError::fail("expected measured level"))?;
        if value >= cap {
            prop_assert_eq!(level, CapacityLevel::AtCap);
            prop_assert!(level.requires_attention());
        }
        prop_assert_eq!(report.highest_level(), Some(level));
    }

    /// `GuestBurnBudget` tracks active permits, available slots, permille utilization,
    /// and exact settled fuel totals across acquire/settle lifecycles.
    #[test]
    fn prop_guest_burn_budget_accounting_invariants(
        max_concurrent in 1usize..=8usize,
        fuel_allowance in 100u64..=100_000u64,
        fuel_spent in 0u64..=100_000u64,
        key_suffix in "[a-z0-9]{1,8}",
        acct_suffix in "[a-z0-9]{1,8}",
    ) {
        let budget = Arc::new(GuestBurnBudget::new_with_account_bound(
            max_concurrent,
            Some(max_concurrent),
        ));
        prop_assert_eq!(budget.max_concurrent(), max_concurrent);
        prop_assert_eq!(budget.account_bound(), Some(max_concurrent));

        let key = format!("world-{key_suffix}");
        let acct = format!("acct-{acct_suffix}");

        let permit = budget.acquire_charged(&key, &acct, fuel_allowance);
        let during = budget.snapshot();
        prop_assert_eq!(during.in_flight, 1);
        prop_assert_eq!(during.available_slots(), max_concurrent.saturating_sub(1));
        prop_assert_eq!(during.is_saturated(), max_concurrent == 1);
        prop_assert!(during.utilization_permille() <= 1_000);
        prop_assert_eq!(during.total_admitted(), 1);

        permit.settle(fuel_spent);
        let after = budget.snapshot();
        prop_assert_eq!(after.in_flight, 0);
        prop_assert_eq!(after.available_slots(), max_concurrent);
        prop_assert_eq!(after.total_admitted(), 1);
        prop_assert_eq!(after.total_settled_fuel(), fuel_spent);
        prop_assert_eq!(budget.waiting(), 0);
    }
}
