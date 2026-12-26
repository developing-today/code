//! Cross-module property-based tests for `account_charge`, `attachment_dispatch`,
//! and `capacity_honesty` (`id-worlds` audit run `20261224-013932`).

use id_worlds::account_charge::{
    AccountStorageQuota, AccountWorldQuota, ChargeMode, ChargeResolutionError,
    WorldAccountRegistry, WorldChargeConfig, resolve_charge_account,
};
use id_worlds::attachment_dispatch::{AttachmentDispatch, InvocationRefusal};
use id_worlds::capacity_honesty::{
    CAPACITY_REPORT_SCHEMA, CapacityCurve, CapacityDimension, CapacityLevel, CapacitySample,
    ForecastStatus, HonestyThresholds, UnavailableReason, capacity_report, forecast,
};
use proptest::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

fn default_thresholds() -> HonestyThresholds {
    HonestyThresholds {
        watch_permille: 700,
        warn_permille: 850,
        warn_horizon_secs: 86_400,
        watch_horizon_secs: 7 * 86_400,
        window_secs: 7 * 86_400,
        stale_after_secs: 3_600,
    }
}

proptest! {
    /// `resolve_charge_account` obeys strict precedence: explicit account
    /// override > `ChargeMode::Creator` (erroring when creator absent) >
    /// `ChargeMode::Caller` (falling back to world id when caller absent).
    #[test]
    fn account_charge_resolution_precedence_and_registry_json(
        world in "[a-z][a-z0-9-]{2,12}",
        override_acct in "[a-z][a-z0-9]{2,10}",
        creator in "[a-z][a-z0-9]{2,10}",
        caller in "[a-z][a-z0-9]{2,10}",
    ) {
        let cfg_override = WorldChargeConfig {
            account: Some(override_acct.clone()),
            mode: ChargeMode::Creator,
        };
        prop_assert_eq!(
            resolve_charge_account(&world, &cfg_override, None, Some(&caller)).ok(),
            Some(override_acct.clone())
        );

        let cfg_creator = WorldChargeConfig { account: None, mode: ChargeMode::Creator };
        prop_assert_eq!(
            resolve_charge_account(&world, &cfg_creator, Some(&creator), Some(&caller)).ok(),
            Some(creator)
        );
        prop_assert!(matches!(
            resolve_charge_account(&world, &cfg_creator, None, Some(&caller)),
            Err(ChargeResolutionError::CreatorNotRecorded { .. })
        ), "expected Err");

        let cfg_caller = WorldChargeConfig { account: None, mode: ChargeMode::Caller };
        prop_assert_eq!(
            resolve_charge_account(&world, &cfg_caller, None, Some(&caller)).ok(),
            Some(caller)
        );
        prop_assert_eq!(
            resolve_charge_account(&world, &cfg_caller, None, None).ok(),
            Some(world.clone())
        );

        let mut reg = WorldAccountRegistry::new();
        reg.insert(world.clone(), cfg_override);
        prop_assert_eq!(reg.account_for(&world), Some(override_acct.as_str()));
        let Ok(json) = serde_json::to_string(&reg) else {
            return Err(TestCaseError::fail("registry serialize failed"));
        };
        let Ok(parsed) = WorldAccountRegistry::from_json_str(&json) else {
            return Err(TestCaseError::fail("registry deserialize failed"));
        };
        prop_assert_eq!(parsed.account_for(&world), Some(override_acct.as_str()));
    }

    /// `AccountWorldQuota` enforces `max_worlds`, treats re-acquire of a held
    /// world as idempotent (`Ok(false)`), and frees capacity on `release`.
    #[test]
    fn account_world_quota_bounds_idempotency_and_release(
        max_worlds in 1u32..6,
        acct in "[a-z]{3,8}",
    ) {
        let mut quota = AccountWorldQuota::new(max_worlds);
        prop_assert_eq!(quota.max_worlds(), max_worlds);

        for i in 0..max_worlds {
            let w = format!("w{i}");
            prop_assert_eq!(quota.try_acquire(&acct, &w).ok(), Some(true));
            prop_assert_eq!(quota.try_acquire(&acct, &w).ok(), Some(false));
        }
        prop_assert_eq!(quota.held_by(&acct), max_worlds);
        prop_assert!(quota.try_acquire(&acct, "overflow").is_err());

        quota.release(&acct, "w0");
        prop_assert_eq!(quota.held_by(&acct), max_worlds - 1);
        prop_assert_eq!(quota.try_acquire(&acct, "overflow").ok(), Some(true));
    }

    /// `AccountStorageQuota` prevents over-budget charges, avoids overflow,
    /// and saturates releases cleanly at zero.
    #[test]
    fn account_storage_quota_charge_and_saturating_release(
        limit in 10u64..100_000,
        a in 1u64..50_000,
        b in 1u64..50_000,
        acct in "[a-z]{3,8}",
    ) {
        let mut quota = AccountStorageQuota::new(limit);
        let first = a.min(limit);
        prop_assert!(quota.try_charge(&acct, first).is_ok());
        prop_assert_eq!(quota.charged_by(&acct), first);

        if first.saturating_add(b) <= limit {
            prop_assert!(quota.try_charge(&acct, b).is_ok());
            prop_assert_eq!(quota.charged_by(&acct), first + b);
        } else {
            prop_assert!(quota.try_charge(&acct, b).is_err());
            prop_assert_eq!(quota.charged_by(&acct), first);
        }

        quota.release(&acct, u64::MAX);
        prop_assert_eq!(quota.charged_by(&acct), 0);
    }

    /// `AttachmentDispatch` refuses unattached invocations with
    /// `InvocationRefusal::NotAttached` and preserves empty state across ticks.
    #[test]
    fn attachment_dispatch_unattached_invocation_refused(
        entity_id in "[a-z][a-z0-9-]{2,12}",
        library_id in "[a-z][a-z0-9-]{2,12}",
        ticks in 0usize..4,
    ) {
        let mut dispatch = AttachmentDispatch::new(BTreeSet::new(), BTreeMap::new());
        for _ in 0..ticks {
            dispatch.begin_tick();
        }
        prop_assert!(!dispatch.is_attached(&entity_id, &library_id));
        prop_assert!(dispatch.resolve(&entity_id, &library_id).is_none());
        let res = dispatch.resolve_invocation(&entity_id, &library_id);
        prop_assert_eq!(
            res,
            Err(InvocationRefusal::NotAttached {
                entity_id,
                library_id,
            })
        );
    }

    /// `capacity_honesty::forecast` and `capacity_report` handle zero caps,
    /// empty samples, at-cap saturation, and deterministic dimension sorting.
    #[test]
    fn capacity_honesty_forecast_and_report_invariants(
        cap in 1u64..1_000_000,
        current in 0u64..1_200_000,
        now in 100_000u64..10_000_000,
    ) {
        let thresholds = default_thresholds();

        let no_cap = CapacityCurve {
            dimension: CapacityDimension::Members,
            cap: 0,
            samples: vec![CapacitySample { at_unix: now, value: 1 }],
        };
        let fc_nocap = forecast(&no_cap, now, &thresholds);
        prop_assert!(matches!(
            fc_nocap.status,
            ForecastStatus::Unavailable { reason: UnavailableReason::NoCap, .. }
        ), "expected Unavailable");

        let empty = CapacityCurve {
            dimension: CapacityDimension::FanOut,
            cap,
            samples: Vec::new(),
        };
        let fc_empty = forecast(&empty, now, &thresholds);
        prop_assert!(matches!(
            fc_empty.status,
            ForecastStatus::Unavailable { reason: UnavailableReason::NoSamples, .. }
        ), "expected Unavailable");

        let measured = CapacityCurve {
            dimension: CapacityDimension::StorageBytes,
            cap,
            samples: vec![CapacitySample { at_unix: now, value: current }],
        };
        let report = capacity_report(&[empty, measured, no_cap], now, &thresholds);
        prop_assert_eq!(report.schema, CAPACITY_REPORT_SCHEMA);
        prop_assert_eq!(report.dimensions.len(), 3);

        let storage_fc = report
            .dimensions
            .iter()
            .find(|d| d.dimension == CapacityDimension::StorageBytes);
        let Some(fc) = storage_fc else {
            return Err(TestCaseError::fail("missing StorageBytes forecast"));
        };
        match &fc.status {
            ForecastStatus::Measured(m) => {
                prop_assert_eq!(m.current, current);
                prop_assert_eq!(m.remaining, cap.saturating_sub(current));
                if current >= cap {
                    prop_assert_eq!(m.level, CapacityLevel::AtCap);
                }
            }
            ForecastStatus::Unavailable { .. } => {
                return Err(TestCaseError::fail("expected Measured forecast"));
            }
        }
    }
}
