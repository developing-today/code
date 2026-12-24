//! Cross-module property-based tests for `account_charge` and `capacity_honesty`
//! (run 20261223-122550, Refs #20785).

use std::collections::{BTreeMap, BTreeSet};

use id_worlds::account_charge::{
    AccountStorageQuota, AccountWorldQuota, ChargeMode, ChargeResolutionError,
    WorldAccountRegistry, WorldChargeConfig, resolve_charge_account,
};
use id_worlds::capacity_honesty::{
    CAPACITY_REPORT_SCHEMA, CapacityCurve, CapacityDimension, CapacityLevel, CapacitySample,
    ForecastStatus, HonestyThresholds, LevelReason, UnavailableReason, capacity_report, forecast,
};
use proptest::prelude::*;

fn charge_mode_strategy() -> impl Strategy<Value = ChargeMode> {
    prop_oneof![Just(ChargeMode::Caller), Just(ChargeMode::Creator)]
}

#[derive(Clone, Debug)]
enum WorldOp {
    Acquire { account: u8, world: u8 },
    Release { account: u8, world: u8 },
}

#[derive(Clone, Debug)]
enum StorageOp {
    Charge { account: u8, bytes: u64 },
    Release { account: u8, bytes: u64 },
}

fn world_op_strategy() -> impl Strategy<Value = WorldOp> {
    prop_oneof![
        (0_u8..4, 0_u8..8).prop_map(|(account, world)| WorldOp::Acquire { account, world }),
        (0_u8..4, 0_u8..8).prop_map(|(account, world)| WorldOp::Release { account, world }),
    ]
}

fn storage_op_strategy() -> impl Strategy<Value = StorageOp> {
    prop_oneof![
        (0_u8..4, prop_oneof![0_u64..4_000, Just(u64::MAX)])
            .prop_map(|(account, bytes)| StorageOp::Charge { account, bytes }),
        (0_u8..4, 0_u64..4_000)
            .prop_map(|(account, bytes)| StorageOp::Release { account, bytes }),
    ]
}

proptest! {
    #[test]
    fn charge_account_resolution_precedence_and_registry_json_round_trip(
        world in "[a-z][a-z0-9-]{1,10}",
        override_account in prop::option::of("[a-z]{3,8}"),
        mode in charge_mode_strategy(),
        creator in prop::option::of("[a-z]{3,8}"),
        caller in prop::option::of("[a-z]{3,8}"),
    ) {
        let config = WorldChargeConfig {
            account: override_account.clone(),
            mode,
        };
        let resolved = resolve_charge_account(
            &world,
            &config,
            creator.as_deref(),
            caller.as_deref(),
        );

        if let Some(acct) = &override_account {
            prop_assert_eq!(
                resolved.map_err(|e| TestCaseError::fail(format!("unexpected err: {e}")))?,
                acct.clone()
            );
        } else if mode == ChargeMode::Creator {
            match &creator {
                Some(c) => {
                    prop_assert_eq!(
                        resolved.map_err(|e| TestCaseError::fail(format!("unexpected err: {e}")))?,
                        c.clone()
                    );
                }
                None => {
                    prop_assert!(matches!(
                        resolved,
                        Err(ChargeResolutionError::CreatorNotRecorded { world: ref w }) if w == &world
                    ), "assertion failed");
                }
            }
        } else {
            let expected = caller.clone().unwrap_or_else(|| world.clone());
            prop_assert_eq!(
                resolved.map_err(|e| TestCaseError::fail(format!("unexpected err: {e}")))?,
                expected
            );
        }

        let mut registry = WorldAccountRegistry::new();
        prop_assert!(registry.is_empty());
        registry.insert(world.clone(), config.clone());
        prop_assert!(!registry.is_empty());
        prop_assert_eq!(registry.config_for(&world), Some(&config));
        prop_assert_eq!(registry.account_for(&world), override_account.as_deref());

        let json = serde_json::to_string(&registry)
            .map_err(|e| TestCaseError::fail(format!("registry serialize failed: {e}")))?;
        let parsed = WorldAccountRegistry::from_json_str(&json)
            .map_err(|e| TestCaseError::fail(format!("registry parse failed: {e}")))?;
        prop_assert_eq!(parsed, registry);
    }

    #[test]
    fn account_world_and_storage_quotas_enforce_bounds_and_atomicity(
        max_worlds in 0_u32..=5,
        max_bytes in prop_oneof![Just(0_u64), 100_u64..10_000],
        world_ops in prop::collection::vec(world_op_strategy(), 1..40),
        storage_ops in prop::collection::vec(storage_op_strategy(), 1..40),
    ) {
        let mut world_quota = AccountWorldQuota::new(max_worlds);
        prop_assert_eq!(world_quota.max_worlds(), max_worlds);
        let mut model_worlds: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

        for op in world_ops {
            match op {
                WorldOp::Acquire { account, world } => {
                    let acct = format!("acct-{account}");
                    let w = format!("world-{world}");
                    let already = model_worlds.get(&acct).is_some_and(|s| s.contains(&w));
                    let held = model_worlds.get(&acct).map_or(0_u32, |s| s.len() as u32);
                    let res = world_quota.try_acquire(&acct, &w);
                    if already {
                        prop_assert_eq!(res, Ok(false));
                    } else if max_worlds > 0 && held >= max_worlds {
                        let Err(refusal) = res else {
                            return Err(TestCaseError::fail("expected AccountWorldRefusal"));
                        };
                        prop_assert_eq!(&refusal.account, &acct);
                        prop_assert_eq!(refusal.limit, max_worlds);
                        prop_assert_eq!(refusal.held, held);
                    } else {
                        prop_assert_eq!(res, Ok(true));
                        model_worlds.entry(acct.clone()).or_default().insert(w.clone());
                    }
                    let expected_held = model_worlds.get(&acct).map_or(0_u32, |s| s.len() as u32);
                    prop_assert_eq!(world_quota.held_by(&acct), expected_held);
                    prop_assert_eq!(
                        world_quota.contains(&acct, &w),
                        model_worlds.get(&acct).is_some_and(|s| s.contains(&w))
                    );
                }
                WorldOp::Release { account, world } => {
                    let acct = format!("acct-{account}");
                    let w = format!("world-{world}");
                    world_quota.release(&acct, &w);
                    if let Some(set) = model_worlds.get_mut(&acct) {
                        set.remove(&w);
                        if set.is_empty() {
                            model_worlds.remove(&acct);
                        }
                    }
                    let expected_held = model_worlds.get(&acct).map_or(0_u32, |s| s.len() as u32);
                    prop_assert_eq!(world_quota.held_by(&acct), expected_held);
                }
            }
        }

        let mut storage_quota = AccountStorageQuota::new(max_bytes);
        prop_assert_eq!(storage_quota.max_bytes(), max_bytes);
        let mut model_bytes: BTreeMap<String, u64> = BTreeMap::new();

        for op in storage_ops {
            match op {
                StorageOp::Charge { account, bytes } => {
                    let acct = format!("acct-{account}");
                    let prev = model_bytes.get(&acct).copied().unwrap_or(0);
                    let res = storage_quota.try_charge(&acct, bytes);
                    match prev.checked_add(bytes) {
                        Some(next) if max_bytes == 0 || next <= max_bytes => {
                            prop_assert_eq!(res, Ok(()));
                            if next == 0 {
                                model_bytes.remove(&acct);
                            } else {
                                model_bytes.insert(acct.clone(), next);
                            }
                        }
                        _ => {
                            let Err(refusal) = res else {
                                return Err(TestCaseError::fail("expected AccountStorageRefusal"));
                            };
                            prop_assert_eq!(&refusal.account, &acct);
                            prop_assert_eq!(refusal.limit_bytes, max_bytes);
                            prop_assert_eq!(refusal.charged_bytes, prev);
                            prop_assert_eq!(refusal.requested_bytes, bytes);
                        }
                    }
                    let expected = model_bytes.get(&acct).copied().unwrap_or(0);
                    prop_assert_eq!(storage_quota.charged_by(&acct), expected);
                }
                StorageOp::Release { account, bytes } => {
                    let acct = format!("acct-{account}");
                    storage_quota.release(&acct, bytes);
                    let next = model_bytes.get(&acct).copied().unwrap_or(0).saturating_sub(bytes);
                    if next == 0 {
                        model_bytes.remove(&acct);
                    } else {
                        model_bytes.insert(acct.clone(), next);
                    }
                    let expected = model_bytes.get(&acct).copied().unwrap_or(0);
                    prop_assert_eq!(storage_quota.charged_by(&acct), expected);
                }
            }
        }
    }

    #[test]
    fn capacity_honesty_forecast_invariants_and_account_storage_bridge(
        cap in prop_oneof![Just(0_u64), 100_u64..50_000],
        now in 200_000_u64..2_000_000,
        window_secs in 600_u64..100_000,
        stale_after_secs in 60_u64..10_000,
        raw_samples in prop::collection::vec((-120_000_i64..20_000_i64, 0_u64..60_000), 0..20),
    ) {
        let thresholds = HonestyThresholds {
            watch_permille: 700,
            warn_permille: 900,
            warn_horizon_secs: 7 * 86_400,
            watch_horizon_secs: 30 * 86_400,
            window_secs,
            stale_after_secs,
        };
        let samples: Vec<CapacitySample> = raw_samples
            .iter()
            .map(|&(delta, value)| {
                let at_unix = if delta >= 0 {
                    now.saturating_add(delta as u64)
                } else {
                    now.saturating_sub(delta.unsigned_abs())
                };
                CapacitySample { at_unix, value }
            })
            .collect();

        let quota = AccountStorageQuota::new(cap);
        let storage_curve = CapacityCurve {
            dimension: CapacityDimension::StorageBytes,
            cap: quota.max_bytes(),
            samples: samples.clone(),
        };
        let member_curve = CapacityCurve {
            dimension: CapacityDimension::Members,
            cap,
            samples,
        };

        let result = forecast(&storage_curve, now, &thresholds);
        let window_start = now.saturating_sub(window_secs);
        let mut in_window: Vec<CapacitySample> = storage_curve
            .samples
            .iter()
            .filter(|s| s.at_unix <= now && s.at_unix >= window_start)
            .copied()
            .collect();
        in_window.sort_by_key(|s| (s.at_unix, s.value));
        in_window.dedup();

        if cap == 0 {
            prop_assert!(matches!(
                result.status,
                ForecastStatus::Unavailable {
                    reason: UnavailableReason::NoCap,
                    measured_at_unix: None
                }
            ), "assertion failed");
        } else if let Some(latest) = in_window.last().copied() {
            if now - latest.at_unix > stale_after_secs {
                prop_assert!(matches!(
                    result.status,
                    ForecastStatus::Unavailable {
                        reason: UnavailableReason::Stale,
                        measured_at_unix: Some(ts)
                    } if ts == latest.at_unix
                ), "assertion failed");
            } else {
                let ForecastStatus::Measured(m) = &result.status else {
                    return Err(TestCaseError::fail("expected Measured forecast"));
                };
                prop_assert_eq!(m.current, latest.value);
                prop_assert_eq!(m.remaining, cap.saturating_sub(latest.value));
                prop_assert_eq!(m.measured_at_unix, latest.at_unix);
                prop_assert_eq!(m.samples_used, in_window.len());
                if latest.value >= cap {
                    prop_assert_eq!(m.level, CapacityLevel::AtCap);
                    prop_assert_eq!(m.eta_secs, Some(0));
                    prop_assert_eq!(&m.reasons, &vec![LevelReason::AtCap]);
                } else {
                    prop_assert_ne!(m.level, CapacityLevel::AtCap);
                    prop_assert_eq!(m.reasons.is_empty(), m.level == CapacityLevel::Ok);
                }
                let distinct_times: BTreeSet<u64> = in_window.iter().map(|s| s.at_unix).collect();
                if distinct_times.len() < 2 {
                    prop_assert!(m.trend.is_none());
                }
            }
        } else {
            prop_assert!(matches!(
                result.status,
                ForecastStatus::Unavailable {
                    reason: UnavailableReason::NoSamples,
                    measured_at_unix: None
                }
            ), "assertion failed");
        }

        let report = capacity_report(&[storage_curve, member_curve], now, &thresholds);
        prop_assert_eq!(report.schema, CAPACITY_REPORT_SCHEMA);
        prop_assert_eq!(report.generated_at_unix, now);
        prop_assert_eq!(report.dimensions.len(), 2);
        prop_assert_eq!(report.dimensions[0].dimension, CapacityDimension::Members);
        prop_assert_eq!(report.dimensions[1].dimension, CapacityDimension::StorageBytes);
        let expected_max = report.dimensions.iter().filter_map(|d| d.level()).max();
        prop_assert_eq!(report.most_urgent().and_then(|d| d.level()), expected_max);
    }
}
