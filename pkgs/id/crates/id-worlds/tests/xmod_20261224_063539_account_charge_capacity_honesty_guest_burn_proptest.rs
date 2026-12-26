//! Cross-module property tests for `account_charge` and `capacity_honesty`
//! (`id-worlds` audit batch `20261224-063539`; `guest_burn.rs` statically audited
//! alongside as `pub(crate)`-only).

use id_worlds::account_charge::{
    AccountStorageQuota, AccountWorldQuota, ChargeMode, ChargeResolutionError,
    WorldAccountRegistry, WorldChargeConfig, resolve_charge_account,
};
use id_worlds::capacity_honesty::{
    CAPACITY_REPORT_SCHEMA, CapacityCurve, CapacityDimension, CapacityLevel, CapacitySample,
    ForecastStatus, HonestyThresholds, UnavailableReason, capacity_report, forecast,
};
use proptest::prelude::*;

fn id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{2,18}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_storage_quota_trajectory_feeds_capacity_honesty_levels(
        account in id_strategy(),
        cap in 1_000u64..100_000u64,
        pct in 0u64..=100u64,
        now in 1_700_000_000u64..1_800_000_000u64,
    ) {
        let mut quota = AccountStorageQuota::new(cap);
        let target_bytes = (cap.saturating_mul(pct)) / 100;
        if target_bytes > 0 {
            quota
                .try_charge(&account, target_bytes)
                .map_err(|err| TestCaseError::fail(format!("try_charge failed: {err}")))?;
        }
        prop_assert_eq!(quota.charged_by(&account), target_bytes);
        prop_assert_eq!(quota.remaining_bytes_for(&account), Some(cap - target_bytes));

        let thresholds = HonestyThresholds::default();
        let curve = CapacityCurve {
            dimension: CapacityDimension::StorageBytes,
            cap,
            samples: vec![
                CapacitySample {
                    at_unix: now - 600,
                    value: target_bytes,
                },
                CapacitySample {
                    at_unix: now - 60,
                    value: target_bytes,
                },
            ],
        };
        let report = capacity_report(std::slice::from_ref(&curve), now, &thresholds);
        prop_assert_eq!(report.schema, CAPACITY_REPORT_SCHEMA);
        prop_assert!(!report.has_unavailable());

        let dim = report
            .dimension(CapacityDimension::StorageBytes)
            .ok_or_else(|| TestCaseError::fail("missing StorageBytes dimension"))?;
        let measured = dim
            .measured()
            .ok_or_else(|| TestCaseError::fail("expected measured forecast"))?;
        prop_assert_eq!(measured.current, target_bytes);

        let permille = target_bytes.saturating_mul(1000) / cap;
        if target_bytes >= cap {
            prop_assert_eq!(measured.level, CapacityLevel::AtCap);
        } else if permille >= u64::from(thresholds.warn_permille) {
            prop_assert_eq!(measured.level, CapacityLevel::Warn);
        } else if permille >= u64::from(thresholds.watch_permille) {
            prop_assert_eq!(measured.level, CapacityLevel::Watch);
        } else {
            prop_assert_eq!(measured.level, CapacityLevel::Ok);
        }
    }

    #[test]
    fn prop_world_quota_acquire_release_and_capacity_exhaustion(
        account in id_strategy(),
        max_worlds in 1u32..8u32,
        now in 1_700_000_000u64..1_800_000_000u64,
    ) {
        let mut quota = AccountWorldQuota::new(max_worlds);
        for i in 0..max_worlds {
            let world = format!("w-{i}");
            let newly = quota
                .try_acquire(&account, &world)
                .map_err(|err| TestCaseError::fail(format!("acquire {i} failed: {err}")))?;
            prop_assert!(newly);
            // Re-acquiring the same world is idempotent and returns false.
            let repeat = quota
                .try_acquire(&account, &world)
                .map_err(|err| TestCaseError::fail(format!("re-acquire {i} failed: {err}")))?;
            prop_assert!(!repeat);
        }
        prop_assert_eq!(quota.held_by(&account), max_worlds);
        prop_assert_eq!(quota.remaining_for(&account), Some(0));
        prop_assert!(quota.try_acquire(&account, "overflow-world").is_err());

        let curve = CapacityCurve {
            dimension: CapacityDimension::Members,
            cap: u64::from(max_worlds),
            samples: vec![CapacitySample {
                at_unix: now,
                value: u64::from(quota.held_by(&account)),
            }],
        };
        let fc = forecast(&curve, now, &HonestyThresholds::default());
        prop_assert_eq!(fc.level(), Some(CapacityLevel::AtCap));

        quota.release(&account, "w-0");
        prop_assert_eq!(quota.held_by(&account), max_worlds - 1);
        prop_assert!(quota.try_acquire(&account, "overflow-world").is_ok());
    }

    #[test]
    fn prop_charge_resolution_precedence_and_registry_json_roundtrip(
        world in id_strategy(),
        override_acct in id_strategy(),
        creator_acct in id_strategy(),
        caller_acct in id_strategy(),
    ) {
        prop_assume!(override_acct != creator_acct && creator_acct != caller_acct);

        // 1. Explicit account override beats Creator and Caller modes.
        let cfg_override = WorldChargeConfig {
            account: Some(override_acct.clone()),
            mode: ChargeMode::Creator,
        };
        let resolved_override = resolve_charge_account(
            &world,
            &cfg_override,
            Some(&creator_acct),
            Some(&caller_acct),
        )
        .map_err(|err| TestCaseError::fail(format!("override resolve failed: {err}")))?;
        prop_assert_eq!(resolved_override, override_acct);

        // 2. Creator mode uses creator when present, and fails visibly when absent.
        let cfg_creator = WorldChargeConfig {
            account: None,
            mode: ChargeMode::Creator,
        };
        let resolved_creator = resolve_charge_account(
            &world,
            &cfg_creator,
            Some(&creator_acct),
            Some(&caller_acct),
        )
        .map_err(|err| TestCaseError::fail(format!("creator resolve failed: {err}")))?;
        prop_assert_eq!(resolved_creator, creator_acct);
        let missing_creator =
            resolve_charge_account(&world, &cfg_creator, None, Some(&caller_acct));
        prop_assert!(matches!(
            missing_creator,
            Err(ChargeResolutionError::CreatorNotRecorded { .. })
        ), "expected Err");

        // 3. Caller mode uses caller if present, else falls back to world id.
        let cfg_caller = WorldChargeConfig::default();
        let resolved_caller =
            resolve_charge_account(&world, &cfg_caller, None, Some(&caller_acct))
                .map_err(|err| TestCaseError::fail(format!("caller resolve failed: {err}")))?;
        prop_assert_eq!(resolved_caller, caller_acct);
        let resolved_world = resolve_charge_account(&world, &cfg_caller, None, None)
            .map_err(|err| TestCaseError::fail(format!("world fallback failed: {err}")))?;
        prop_assert_eq!(resolved_world, world.clone());

        // 4. WorldAccountRegistry JSON round-trip preserves entries.
        let mut reg = WorldAccountRegistry::new();
        reg.insert(world.clone(), cfg_override.clone());
        let json = serde_json::to_string(&reg)
            .map_err(|err| TestCaseError::fail(format!("registry serialize failed: {err}")))?;
        let parsed = WorldAccountRegistry::from_json_str(&json)
            .map_err(|err| TestCaseError::fail(format!("registry parse failed: {err}")))?;
        prop_assert_eq!(parsed.len(), 1);
        prop_assert_eq!(parsed.config_for(&world), Some(&cfg_override));
    }

    #[test]
    fn prop_storage_quota_over_cap_refused_and_release_saturates_at_zero(
        account in id_strategy(),
        cap in 100u64..10_000u64,
        charge in 1u64..100u64,
        over_release in 1u64..5_000u64,
    ) {
        let mut quota = AccountStorageQuota::new(cap);
        prop_assert!(quota.try_charge(&account, charge).is_ok());
        let remaining = cap - charge;
        prop_assert!(quota.try_charge(&account, remaining + 1).is_err());
        prop_assert_eq!(quota.charged_by(&account), charge);

        // Releasing more than charged saturates cleanly to 0 without underflow.
        quota.release(&account, charge.saturating_add(over_release));
        prop_assert_eq!(quota.charged_by(&account), 0);
        prop_assert_eq!(quota.total_charged_bytes(), 0);
    }

    #[test]
    fn prop_capacity_honesty_unavailable_on_zero_cap_or_stale_samples(
        cap in 10u64..10_000u64,
        now in 1_700_000_000u64..1_800_000_000u64,
        extra_age in 1u64..7_200u64,
    ) {
        let thresholds = HonestyThresholds::default();

        let no_cap = CapacityCurve {
            dimension: CapacityDimension::FanOut,
            cap: 0,
            samples: vec![CapacitySample {
                at_unix: now,
                value: 5,
            }],
        };
        let fc_no_cap = forecast(&no_cap, now, &thresholds);
        prop_assert!(!fc_no_cap.is_available());
        prop_assert!(matches!(
            fc_no_cap.status,
            ForecastStatus::Unavailable {
                reason: UnavailableReason::NoCap,
                ..
            }
        ), "expected Unavailable");

        let stale = CapacityCurve {
            dimension: CapacityDimension::StorageBytes,
            cap,
            samples: vec![CapacitySample {
                at_unix: now - thresholds.stale_after_secs - extra_age,
                value: cap / 2,
            }],
        };
        let fc_stale = forecast(&stale, now, &thresholds);
        prop_assert!(!fc_stale.is_available());
        prop_assert!(matches!(
            fc_stale.status,
            ForecastStatus::Unavailable {
                reason: UnavailableReason::Stale,
                ..
            }
        ), "expected Unavailable");
    }
}
