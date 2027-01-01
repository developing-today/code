//! Audit property-based and boundary tests for `id_worlds::account_charge` (Refs #20785).

use std::collections::{BTreeMap, BTreeSet};

use id_worlds::account_charge::{
    AccountStorageQuota, AccountStorageRefusal, AccountWorldQuota, AccountWorldRefusal, ChargeMode,
    ChargeResolutionError, WorldAccountRegistry, WorldChargeConfig, resolve_charge_account,
};
use proptest::prelude::*;

fn account_name(idx: usize) -> String {
    format!("acct-{idx}")
}

fn world_name(idx: usize) -> String {
    format!("world-{idx}")
}

proptest! {
    #[test]
    fn registry_json_roundtrip_and_lookup_consistency(
        entries in prop::collection::btree_map(
            "[a-z0-9_-]{1,16}",
            (prop::option::of("[a-z0-9_-]{1,16}"), any::<bool>()),
            0..=16,
        ),
    ) {
        let mut registry = WorldAccountRegistry::new();
        for (world, (account, is_creator)) in &entries {
            let mode = if *is_creator {
                ChargeMode::Creator
            } else {
                ChargeMode::Caller
            };
            registry.insert(
                world.clone(),
                WorldChargeConfig {
                    account: account.clone(),
                    mode,
                },
            );
        }

        prop_assert_eq!(registry.len(), entries.len());
        prop_assert_eq!(registry.is_empty(), entries.is_empty());

        let json = serde_json::to_string(&registry)
            .map_err(|err| TestCaseError::fail(format!("serialize failed: {err}")))?;
        let parsed = WorldAccountRegistry::from_json_str(&json)
            .map_err(|err| TestCaseError::fail(format!("parse failed: {err}")))?;

        prop_assert_eq!(&parsed, &registry);
        for (world, (account, is_creator)) in &entries {
            let expected_mode = if *is_creator {
                ChargeMode::Creator
            } else {
                ChargeMode::Caller
            };
            let cfg = parsed.config_for(world);
            prop_assert!(cfg.is_some());
            if let Some(cfg) = cfg {
                prop_assert_eq!(&cfg.account, account);
                prop_assert_eq!(cfg.mode, expected_mode);
            }
            prop_assert_eq!(parsed.account_for(world), account.as_deref());
        }
        prop_assert!(parsed.config_for("__absent_world_sentinel__").is_none());
        prop_assert!(parsed.account_for("__absent_world_sentinel__").is_none());
    }

    #[test]
    fn resolve_charge_account_precedence_and_fail_closed(
        world in "[a-z0-9_-]{1,16}",
        explicit_account in prop::option::of("[a-z0-9_-]{1,16}"),
        is_creator_mode in any::<bool>(),
        creator in prop::option::of("[a-z0-9_-]{1,16}"),
        caller in prop::option::of("[a-z0-9_-]{1,16}"),
    ) {
        let mode = if is_creator_mode {
            ChargeMode::Creator
        } else {
            ChargeMode::Caller
        };
        let cfg = WorldChargeConfig {
            account: explicit_account.clone(),
            mode,
        };

        let resolved = resolve_charge_account(&world, &cfg, creator.as_deref(), caller.as_deref());

        if let Some(explicit) = explicit_account {
            match resolved {
                Ok(acct) => prop_assert_eq!(acct, explicit),
                Err(err) => {
                    return Err(TestCaseError::fail(format!(
                        "explicit account override must not fail: {err}"
                    )));
                }
            }
        } else if mode == ChargeMode::Creator {
            match creator {
                Some(expected_creator) => match resolved {
                    Ok(acct) => prop_assert_eq!(acct, expected_creator),
                    Err(err) => {
                        return Err(TestCaseError::fail(format!(
                            "creator mode with creator must succeed: {err}"
                        )));
                    }
                },
                None => match resolved {
                    Err(ChargeResolutionError::CreatorNotRecorded { world: err_world }) => {
                        prop_assert_eq!(err_world, world);
                    }
                    Ok(acct) => {
                        return Err(TestCaseError::fail(format!(
                            "creator mode without creator must fail closed, got {acct}"
                        )));
                    }
                },
            }
        } else {
            let expected = caller.unwrap_or_else(|| world.clone());
            match resolved {
                Ok(acct) => prop_assert_eq!(acct, expected),
                Err(err) => {
                    return Err(TestCaseError::fail(format!(
                        "caller mode must not fail: {err}"
                    )));
                }
            }
        }
    }

    #[test]
    fn world_quota_state_machine_invariants(
        max_worlds in 0u32..=6,
        ops in prop::collection::vec((any::<bool>(), 0usize..4, 0usize..8), 0..=48),
    ) {
        let mut quota = AccountWorldQuota::new(max_worlds);
        let mut oracle: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

        prop_assert_eq!(quota.max_worlds(), max_worlds);

        for (is_acquire, acct_idx, world_idx) in ops {
            let acct = account_name(acct_idx);
            let world = world_name(world_idx);

            if is_acquire {
                let already_held = oracle
                    .get(&acct)
                    .is_some_and(|worlds| worlds.contains(&world));
                let current_len = oracle
                    .get(&acct)
                    .map_or(0u32, |worlds| u32::try_from(worlds.len()).unwrap_or(u32::MAX));

                let result = quota.try_acquire(&acct, &world);
                if already_held {
                    prop_assert_eq!(result, Ok(false));
                } else if max_worlds > 0 && current_len >= max_worlds {
                    prop_assert_eq!(
                        result,
                        Err(AccountWorldRefusal {
                            account: acct.clone(),
                            limit: max_worlds,
                            held: current_len,
                        })
                    );
                } else {
                    prop_assert_eq!(result, Ok(true));
                    oracle.entry(acct.clone()).or_default().insert(world.clone());
                }
            } else {
                quota.release(&acct, &world);
                if let Some(worlds) = oracle.get_mut(&acct) {
                    worlds.remove(&world);
                    if worlds.is_empty() {
                        oracle.remove(&acct);
                    }
                }
            }

            let oracle_total: usize = oracle.values().map(BTreeSet::len).sum();
            prop_assert_eq!(quota.account_count(), oracle.len());
            prop_assert_eq!(quota.total_held(), oracle_total);

            for idx in 0usize..4 {
                let probe = account_name(idx);
                let expected_held = oracle
                    .get(&probe)
                    .map_or(0u32, |worlds| u32::try_from(worlds.len()).unwrap_or(u32::MAX));
                prop_assert_eq!(quota.held_by(&probe), expected_held);
                if max_worlds == 0 {
                    prop_assert_eq!(quota.remaining_for(&probe), None);
                } else {
                    prop_assert_eq!(
                        quota.remaining_for(&probe),
                        Some(max_worlds.saturating_sub(expected_held))
                    );
                }
            }
        }
    }

    #[test]
    fn storage_quota_atomic_charge_release_invariants(
        max_bytes in 0u64..=10_000,
        ops in prop::collection::vec((any::<bool>(), 0usize..4, 0u64..=12_000), 0..=48),
    ) {
        let mut quota = AccountStorageQuota::new(max_bytes);
        let mut oracle: BTreeMap<String, u64> = BTreeMap::new();

        prop_assert_eq!(quota.max_bytes(), max_bytes);

        for (is_charge, acct_idx, delta) in ops {
            let acct = account_name(acct_idx);
            let current = oracle.get(&acct).copied().unwrap_or(0);

            if is_charge {
                let result = quota.try_charge(&acct, delta);
                match current.checked_add(delta) {
                    Some(total) if max_bytes == 0 || total <= max_bytes => {
                        prop_assert_eq!(result, Ok(()));
                        if total == 0 {
                            oracle.remove(&acct);
                        } else {
                            oracle.insert(acct.clone(), total);
                        }
                    }
                    _ => {
                        prop_assert_eq!(
                            result,
                            Err(AccountStorageRefusal {
                                account: acct.clone(),
                                limit_bytes: max_bytes,
                                charged_bytes: current,
                                requested_bytes: delta,
                            })
                        );
                    }
                }
            } else {
                quota.release(&acct, delta);
                let remaining = current.saturating_sub(delta);
                if remaining == 0 {
                    oracle.remove(&acct);
                } else {
                    oracle.insert(acct.clone(), remaining);
                }
            }

            let oracle_total = oracle.values().copied().fold(0u64, u64::saturating_add);
            prop_assert_eq!(quota.account_count(), oracle.len());
            prop_assert_eq!(quota.total_charged_bytes(), oracle_total);

            for idx in 0usize..4 {
                let probe = account_name(idx);
                let expected = oracle.get(&probe).copied().unwrap_or(0);
                prop_assert_eq!(quota.charged_by(&probe), expected);
                if max_bytes == 0 {
                    prop_assert_eq!(quota.remaining_bytes_for(&probe), None);
                } else {
                    prop_assert_eq!(
                        quota.remaining_bytes_for(&probe),
                        Some(max_bytes.saturating_sub(expected))
                    );
                }
            }
        }
    }
}

#[test]
fn storage_quota_u64_max_overflow_and_total_saturation() {
    let mut quota = AccountStorageQuota::new(0);
    assert_eq!(quota.try_charge("acct-a", 0), Ok(()));
    assert_eq!(quota.account_count(), 0);

    assert_eq!(quota.try_charge("acct-a", u64::MAX), Ok(()));
    assert_eq!(quota.charged_by("acct-a"), u64::MAX);
    assert_eq!(quota.try_charge("acct-a", 0), Ok(()));
    assert_eq!(
        quota.try_charge("acct-a", 1),
        Err(AccountStorageRefusal {
            account: String::from("acct-a"),
            limit_bytes: 0,
            charged_bytes: u64::MAX,
            requested_bytes: 1,
        })
    );
    assert_eq!(quota.charged_by("acct-a"), u64::MAX);

    assert_eq!(quota.try_charge("acct-b", u64::MAX), Ok(()));
    assert_eq!(quota.account_count(), 2);
    assert_eq!(quota.total_charged_bytes(), u64::MAX);

    quota.release("acct-a", u64::MAX);
    quota.release("acct-b", u64::MAX);
    assert_eq!(quota.account_count(), 0);
    assert_eq!(quota.total_charged_bytes(), 0);
}

#[test]
fn registry_rejects_unknown_fields_and_display_formatting() {
    assert!(WorldAccountRegistry::from_json_str(r#"{"worlds":{},"extra":1}"#).is_err());
    assert!(
        WorldAccountRegistry::from_json_str(r#"{"worlds":{"w":{"mode":"caller","bogus":true}}}"#)
            .is_err()
    );
    assert!(
        WorldAccountRegistry::from_json_str(r#"{"worlds":{"w":{"mode":"unknown_mode"}}}"#).is_err()
    );

    let default_parsed = WorldAccountRegistry::from_json_str(r#"{"worlds":{"w":{}}}"#);
    assert!(default_parsed.is_ok());
    if let Ok(registry) = default_parsed {
        assert_eq!(
            registry.config_for("w"),
            Some(&WorldChargeConfig {
                account: None,
                mode: ChargeMode::Caller,
            })
        );
    }

    let world_refusal = AccountWorldRefusal {
        account: String::from("acct-1"),
        limit: 2,
        held: 2,
    };
    let world_msg = world_refusal.to_string();
    assert!(world_msg.contains("acct-1"));
    assert!(world_msg.contains("2-world quota"));

    let storage_refusal = AccountStorageRefusal {
        account: String::from("acct-2"),
        limit_bytes: 1024,
        charged_bytes: 900,
        requested_bytes: 200,
    };
    let storage_msg = storage_refusal.to_string();
    assert!(storage_msg.contains("acct-2"));
    assert!(storage_msg.contains("1024-byte storage quota"));

    let resolution_err = ChargeResolutionError::CreatorNotRecorded {
        world: String::from("world-9"),
    };
    let res_msg = resolution_err.to_string();
    assert!(res_msg.contains("world-9"));
}
