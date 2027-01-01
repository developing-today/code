//! Property-based tests for `id_worlds::account_charge` covering registry JSON
//! strictness, 4-step charge-account resolution precedence, and per-account
//! world-count and storage-byte quota ledgers.

use std::collections::{BTreeMap, BTreeSet};

use id_worlds::account_charge::{
    AccountStorageQuota, AccountStorageRefusal, AccountWorldQuota, AccountWorldRefusal, ChargeMode,
    ChargeResolutionError, WorldAccountRegistry, WorldChargeConfig, resolve_charge_account,
};
use proptest::prelude::*;

fn arb_mode() -> impl Strategy<Value = ChargeMode> {
    prop_oneof![Just(ChargeMode::Caller), Just(ChargeMode::Creator)]
}

fn arb_config() -> impl Strategy<Value = WorldChargeConfig> {
    (
        prop_oneof![Just(None), "[a-z0-9_-]{2,12}".prop_map(Some)],
        arb_mode(),
    )
        .prop_map(|(account, mode)| WorldChargeConfig { account, mode })
}

proptest! {
    #[test]
    fn world_account_registry_json_roundtrip_and_strictness(
        entries in prop::collection::btree_map("[a-z0-9-]{2,12}", arb_config(), 0..8),
    ) {
        let mut reg = WorldAccountRegistry::new();
        for (w, cfg) in &entries {
            reg.insert(w.clone(), cfg.clone());
        }
        prop_assert_eq!(reg.len(), entries.len());
        prop_assert_eq!(reg.is_empty(), entries.is_empty());

        for (w, cfg) in &entries {
            prop_assert_eq!(reg.config_for(w), Some(cfg));
            prop_assert_eq!(reg.account_for(w), cfg.account.as_deref());
        }

        let encoded = serde_json::to_string(&reg);
        prop_assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            let decoded = WorldAccountRegistry::from_json_str(&json);
            prop_assert!(decoded.is_ok());
            if let Ok(parsed) = decoded {
                prop_assert_eq!(parsed, reg);
            }
        }

        // Unknown top-level field or unknown mode must be rejected.
        prop_assert!(WorldAccountRegistry::from_json_str(r#"{"worlds":{},"extra":1}"#).is_err(), "assertion failed");
        prop_assert!(
            WorldAccountRegistry::from_json_str(r#"{"worlds":{"w1":{"mode":"invalid"}}}"#).is_err(),
            "assertion failed"
        );
    }

    #[test]
    fn resolve_charge_account_four_step_precedence(
        world in "[a-z0-9-]{2,12}",
        config in arb_config(),
        creator in prop_oneof![Just(None), "creator-[a-z0-9]{2,8}".prop_map(Some)],
        caller in prop_oneof![Just(None), "caller-[a-z0-9]{2,8}".prop_map(Some)],
    ) {
        let res = resolve_charge_account(
            &world,
            &config,
            creator.as_deref(),
            caller.as_deref(),
        );

        if let Some(ref explicit) = config.account {
            let ok = res.ok();
            prop_assert_eq!(ok.as_deref(), Some(explicit.as_str()));
        } else if config.mode == ChargeMode::Creator {
            match creator {
                Some(ref c) => {
                    let ok = res.ok();
                    prop_assert_eq!(ok.as_deref(), Some(c.as_str()));
                }
                None => prop_assert!(matches!(
                    res,
                    Err(ChargeResolutionError::CreatorNotRecorded { world: ref w }) if w == &world
                ), "assertion failed"),
            }
        } else {
            let expected = caller.as_deref().unwrap_or(&world);
            let ok = res.ok();
            prop_assert_eq!(ok.as_deref(), Some(expected));
        }
    }

    #[test]
    fn account_world_quota_acquire_reopen_refusal_and_release(
        max_worlds in 0u32..5u32,
        ops in prop::collection::vec(
            (any::<bool>(), "acct-[0-2]", "w-[0-6]"),
            0..30,
        ),
    ) {
        let mut quota = AccountWorldQuota::new(max_worlds);
        prop_assert_eq!(quota.max_worlds(), max_worlds);
        let mut model: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

        for (is_acquire, acct, world) in ops {
            if is_acquire {
                let already = model.get(&acct).is_some_and(|s| s.contains(&world));
                let cur_held = u32::try_from(model.get(&acct).map_or(0, BTreeSet::len))
                    .unwrap_or(u32::MAX);
                let res = quota.try_acquire(&acct, &world);
                if already {
                    prop_assert_eq!(res, Ok(false));
                } else if max_worlds > 0 && cur_held >= max_worlds {
                    prop_assert_eq!(
                        res,
                        Err(AccountWorldRefusal {
                            account: acct.clone(),
                            limit: max_worlds,
                            held: cur_held,
                        })
                    );
                } else {
                    prop_assert_eq!(res, Ok(true));
                    model.entry(acct.clone()).or_default().insert(world.clone());
                }
            } else {
                quota.release(&acct, &world);
                if let Some(set) = model.get_mut(&acct) {
                    set.remove(&world);
                    if set.is_empty() {
                        model.remove(&acct);
                    }
                }
            }

            prop_assert_eq!(quota.account_count(), model.len());
            let expected_total: usize = model.values().map(BTreeSet::len).sum();
            prop_assert_eq!(quota.total_held(), expected_total);
            for a in ["acct-0", "acct-1", "acct-2"] {
                let exp_held = u32::try_from(model.get(a).map_or(0, BTreeSet::len))
                    .unwrap_or(u32::MAX);
                prop_assert_eq!(quota.held_by(a), exp_held);
                let exp_rem = if max_worlds == 0 {
                    None
                } else {
                    Some(max_worlds.saturating_sub(exp_held))
                };
                prop_assert_eq!(quota.remaining_for(a), exp_rem);
            }
        }
    }

    #[test]
    fn account_storage_quota_charge_overflow_refusal_and_release(
        max_bytes in prop_oneof![Just(0u64), 1u64..1_000u64],
        ops in prop::collection::vec(
            (
                any::<bool>(),
                "acct-[0-2]",
                prop_oneof![0u64..400u64, Just(u64::MAX)],
            ),
            0..30,
        ),
    ) {
        let mut quota = AccountStorageQuota::new(max_bytes);
        prop_assert_eq!(quota.max_bytes(), max_bytes);
        let mut model: BTreeMap<String, u64> = BTreeMap::new();

        for (is_charge, acct, bytes) in ops {
            if is_charge {
                let cur = model.get(&acct).copied().unwrap_or(0);
                let res = quota.try_charge(&acct, bytes);
                match cur.checked_add(bytes) {
                    Some(total) if max_bytes == 0 || total <= max_bytes => {
                        prop_assert_eq!(res, Ok(()));
                        if total == 0 {
                            model.remove(&acct);
                        } else {
                            model.insert(acct.clone(), total);
                        }
                    }
                    _ => {
                        prop_assert_eq!(
                            res,
                            Err(AccountStorageRefusal {
                                account: acct.clone(),
                                limit_bytes: max_bytes,
                                charged_bytes: cur,
                                requested_bytes: bytes,
                            })
                        );
                    }
                }
            } else {
                quota.release(&acct, bytes);
                let rem = model.get(&acct).copied().unwrap_or(0).saturating_sub(bytes);
                if rem == 0 {
                    model.remove(&acct);
                } else {
                    model.insert(acct.clone(), rem);
                }
            }

            prop_assert_eq!(quota.account_count(), model.len());
            let exp_total = model.values().copied().fold(0u64, u64::saturating_add);
            prop_assert_eq!(quota.total_charged_bytes(), exp_total);
            for a in ["acct-0", "acct-1", "acct-2"] {
                let exp_charged = model.get(a).copied().unwrap_or(0);
                prop_assert_eq!(quota.charged_by(a), exp_charged);
                let exp_rem = if max_bytes == 0 {
                    None
                } else {
                    Some(max_bytes.saturating_sub(exp_charged))
                };
                prop_assert_eq!(quota.remaining_bytes_for(a), exp_rem);
            }
        }
    }
}
