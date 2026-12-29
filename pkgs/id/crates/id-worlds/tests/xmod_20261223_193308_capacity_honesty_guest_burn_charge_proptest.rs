//! Cross-module property-based tests for `capacity_honesty`, `guest_burn`, and
//! `account_charge` (`id-worlds` audit batch `20261223-193308`).

use std::sync::Arc;

use id_worlds::account_charge::{
    AccountStorageQuota, AccountWorldQuota, ChargeMode, WorldAccountRegistry, WorldChargeConfig,
    resolve_charge_account,
};
use id_worlds::capacity_honesty::{
    CAPACITY_REPORT_SCHEMA, CapacityCurve, CapacityDimension, CapacityLevel, CapacitySample,
    ForecastStatus, HonestyThresholds, UnavailableReason, capacity_report, forecast,
};
use id_worlds::guest_burn::GuestBurnBudget;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `capacity_honesty::forecast` is invariant to input sample order, reports
    /// `UnavailableReason::NoCap` when `cap == 0`, satisfies
    /// `remaining == cap.saturating_sub(current)`, and raises
    /// `CapacityLevel::AtCap` with `eta_secs == Some(0)` whenever `current >= cap`.
    #[test]
    fn capacity_forecast_sample_order_invariance_and_cap_bounds(
        cap in 1_u64..=10_000,
        raw_samples in prop::collection::vec((0_u64..=3_000, 0_u64..=12_000), 1..=6),
        now_unix in 100_000_u64..=200_000,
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

        if let ForecastStatus::Measured(measured) = fa.status {
            prop_assert_eq!(measured.remaining, cap.saturating_sub(measured.current));
            if measured.current >= cap {
                prop_assert_eq!(measured.level, CapacityLevel::AtCap);
                prop_assert_eq!(measured.eta_secs, Some(0));
            }
        } else {
            return Err(TestCaseError::fail("expected Measured forecast for fresh samples"));
        }

        let no_cap_curve = CapacityCurve {
            dimension: CapacityDimension::Members,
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
        ), "assertion failed");
    }

    /// `capacity_report` stamps `CAPACITY_REPORT_SCHEMA`, and `most_urgent()`
    /// returns `None` iff no dimension is measured, otherwise returning a
    /// dimension whose urgency level is maximal across all measured dimensions.
    #[test]
    fn capacity_report_most_urgent_matches_max_level(
        cap_m in 0_u64..=1_000,
        val_m in 0_u64..=1_200,
        cap_s in 0_u64..=1_000,
        val_s in 0_u64..=1_200,
        cap_f in 0_u64..=1_000,
        val_f in 0_u64..=1_200,
    ) {
        let now_unix = 500_000_u64;
        let thresholds = HonestyThresholds::default();
        let curves = vec![
            CapacityCurve {
                dimension: CapacityDimension::Members,
                cap: cap_m,
                samples: vec![CapacitySample {
                    at_unix: now_unix,
                    value: val_m,
                }],
            },
            CapacityCurve {
                dimension: CapacityDimension::StorageBytes,
                cap: cap_s,
                samples: vec![CapacitySample {
                    at_unix: now_unix,
                    value: val_s,
                }],
            },
            CapacityCurve {
                dimension: CapacityDimension::FanOut,
                cap: cap_f,
                samples: vec![CapacitySample {
                    at_unix: now_unix,
                    value: val_f,
                }],
            },
        ];

        let report = capacity_report(&curves, now_unix, &thresholds);
        prop_assert_eq!(report.schema, CAPACITY_REPORT_SCHEMA);
        prop_assert_eq!(report.dimensions.len(), 3);

        let max_level = report.dimensions.iter().filter_map(|d| d.level()).max();
        prop_assert_eq!(report.most_urgent().and_then(|d| d.level()), max_level);
    }

    /// `GuestBurnBudget` clamps zero bounds to at least 1, returns `in_flight`
    /// to 0 after every permit settles, and conserves total settled fuel across
    /// both key and account snapshots.
    #[test]
    fn guest_burn_budget_clamping_and_settle_conservation(
        max_conc in 0_usize..=8,
        acct_bound in 0_usize..=8,
        fuels in prop::collection::vec(0_u64..=10_000, 1..=6),
    ) {
        let budget = Arc::new(GuestBurnBudget::new_with_account_bound(max_conc, acct_bound));
        prop_assert!(budget.max_concurrent() >= 1);
        prop_assert_eq!(budget.account_bound(), Some(acct_bound.max(1)));

        let mut expected_total = 0_u64;
        for fuel in fuels {
            let permit = budget.acquire_charged("world-burn", "acct-burn", 50_000);
            let mid = budget.snapshot();
            prop_assert_eq!(mid.in_flight, 1);
            permit.settle(fuel);
            expected_total = expected_total.saturating_add(fuel);
        }

        let after = budget.snapshot();
        prop_assert_eq!(after.in_flight, 0);
        prop_assert_eq!(
            after.keys.get("world-burn").map(|k| k.settled_fuel),
            Some(expected_total)
        );
        prop_assert_eq!(
            after.accounts.get("acct-burn").map(|a| a.settled_fuel),
            Some(expected_total)
        );
    }

    /// `AccountWorldQuota` enforces `max_worlds`, treats re-acquisition of an
    /// already held world as idempotent (`Ok(false)`), and frees capacity on
    /// `release`.
    #[test]
    fn account_world_quota_cap_idempotence_and_release(
        max_worlds in 1_u32..=8,
        extra_worlds in 1_u32..=4,
    ) {
        let mut quota = AccountWorldQuota::new(max_worlds);
        prop_assert_eq!(quota.max_worlds(), max_worlds);

        for i in 0..max_worlds {
            let w = format!("w-{i}");
            let Ok(first) = quota.try_acquire("acct-q", &w) else {
                return Err(TestCaseError::fail("expected acquire below cap to succeed"));
            };
            prop_assert!(first);
            let Ok(second) = quota.try_acquire("acct-q", &w) else {
                return Err(TestCaseError::fail("expected idempotent re-acquire to succeed"));
            };
            prop_assert!(!second);
        }
        prop_assert_eq!(quota.held_by("acct-q"), max_worlds);

        for j in 0..extra_worlds {
            let w = format!("overflow-{j}");
            prop_assert!(quota.try_acquire("acct-q", &w).is_err());
        }

        quota.release("acct-q", "w-0");
        prop_assert_eq!(quota.held_by("acct-q"), max_worlds - 1);
        let Ok(replaced) = quota.try_acquire("acct-q", "w-replacement") else {
            return Err(TestCaseError::fail("expected acquire after release to succeed"));
        };
        prop_assert!(replaced);
        prop_assert_eq!(quota.held_by("acct-q"), max_worlds);
    }

    /// `AccountStorageQuota` admits charges iff `charged + requested <= max`,
    /// saturates releases at 0, and `resolve_charge_account` +
    /// `WorldAccountRegistry` preserve explicit overrides and mode routing.
    #[test]
    fn account_storage_quota_and_charge_resolution_invariants(
        max_bytes in 1_u64..=10_000,
        first_charge in 0_u64..=12_000,
        release_bytes in 0_u64..=12_000,
        mode_is_creator in any::<bool>(),
        override_acct in prop::option::of("[a-z0-9_-]{1,12}"),
    ) {
        let mut storage = AccountStorageQuota::new(max_bytes);
        let res = storage.try_charge("acct-s", first_charge);
        if first_charge <= max_bytes {
            prop_assert!(res.is_ok());
            prop_assert_eq!(storage.charged_by("acct-s"), first_charge);
        } else {
            prop_assert!(res.is_err());
            prop_assert_eq!(storage.charged_by("acct-s"), 0);
        }

        let before_release = storage.charged_by("acct-s");
        storage.release("acct-s", release_bytes);
        prop_assert_eq!(
            storage.charged_by("acct-s"),
            before_release.saturating_sub(release_bytes)
        );

        let mode = if mode_is_creator {
            ChargeMode::Creator
        } else {
            ChargeMode::Caller
        };
        let cfg = WorldChargeConfig {
            account: override_acct.clone(),
            mode,
        };
        let Ok(resolved) = resolve_charge_account("w-res", &cfg, Some("creator-1"), Some("caller-1")) else {
            return Err(TestCaseError::fail("resolve_charge_account failed with both principals"));
        };
        let expected = match override_acct {
            Some(ref acct) => acct.as_str(),
            None if mode_is_creator => "creator-1",
            None => "caller-1",
        };
        prop_assert_eq!(resolved.as_str(), expected);

        let mut reg = WorldAccountRegistry::new();
        reg.insert("w-res", cfg);
        let Ok(json) = serde_json::to_string(&reg) else {
            return Err(TestCaseError::fail("failed to serialize WorldAccountRegistry"));
        };
        let Ok(parsed) = WorldAccountRegistry::from_json_str(&json) else {
            return Err(TestCaseError::fail("failed to parse WorldAccountRegistry"));
        };
        prop_assert_eq!(parsed.account_for("w-res"), override_acct.as_deref());
    }
}
