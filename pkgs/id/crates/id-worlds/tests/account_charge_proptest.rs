//! Property-based tests for `id_worlds::account_charge` (`#20785`).
//!
//! Verifies per-account world-count and storage-byte quota ledgers (bounds,
//! idempotency, overflow refusal, atomic non-mutation on refusal, saturating
//! release and empty-account pruning), `WorldAccountRegistry` JSON round-trip
//! with `deny_unknown_fields`, and `resolve_charge_account` precedence rules.

use std::collections::BTreeMap;

use id_worlds::account_charge::{
    AccountStorageQuota, AccountStorageRefusal, AccountWorldQuota, AccountWorldRefusal, ChargeMode,
    ChargeResolutionError, WorldAccountRegistry, WorldChargeConfig, resolve_charge_account,
};
use proptest::prelude::*;

fn arb_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,15}"
}

fn arb_mode() -> impl Strategy<Value = ChargeMode> {
    prop_oneof![Just(ChargeMode::Caller), Just(ChargeMode::Creator)]
}

proptest! {
    /// `AccountWorldQuota` enforces `max_worlds` strictly when non-zero, allows
    /// idempotent re-acquires of already-held worlds even at capacity, leaves
    /// state untouched on refusal, and drops empty accounts upon release.
    #[test]
    fn world_quota_acquire_reopen_refusal_and_release_invariants(
        max_worlds in 1_u32..8,
        account in arb_id(),
        other_account in arb_id(),
        worlds in prop::collection::vec(arb_id(), 1..16),
    ) {
        prop_assume!(account != other_account);
        let mut quota = AccountWorldQuota::new(max_worlds);
        prop_assert_eq!(quota.max_worlds(), max_worlds);
        prop_assert_eq!(quota.remaining_for(&account), Some(max_worlds));

        for w in &worlds {
            let held_before = quota.held_by(&account);
            let already = quota.contains(&account, w);
            let res = quota.try_acquire(&account, w);
            if already {
                prop_assert_eq!(res, Ok(false));
                prop_assert_eq!(quota.held_by(&account), held_before);
            } else if held_before < max_worlds {
                prop_assert_eq!(res, Ok(true));
                prop_assert_eq!(quota.held_by(&account), held_before + 1);
                prop_assert!(quota.contains(&account, w));
            } else {
                prop_assert_eq!(
                    res,
                    Err(AccountWorldRefusal {
                        account: account.clone(),
                        limit: max_worlds,
                        held: held_before,
                    })
                );
                prop_assert_eq!(quota.held_by(&account), held_before);
                prop_assert!(!quota.contains(&account, w));
            }
            prop_assert_eq!(
                quota.remaining_for(&account),
                Some(max_worlds.saturating_sub(quota.held_by(&account)))
            );
        }

        // Another account is unaffected by `account`'s holds.
        prop_assert_eq!(quota.held_by(&other_account), 0);
        prop_assert_eq!(quota.remaining_for(&other_account), Some(max_worlds));

        // Releasing all worlds drops the account entry completely.
        for w in &worlds {
            quota.release(&account, w);
        }
        prop_assert_eq!(quota.held_by(&account), 0);
        prop_assert_eq!(quota.account_count(), 0);
        prop_assert_eq!(quota.total_held(), 0);
    }

    /// `AccountStorageQuota` enforces `max_bytes` atomically, refuses `u64`
    /// overflow even in unbounded mode (`max_bytes == 0`), saturates release at
    /// zero, and drops zero-balance accounts.
    #[test]
    fn storage_quota_charge_overflow_and_release_invariants(
        max_bytes in 1_u64..100_000,
        account in arb_id(),
        charges in prop::collection::vec(0_u64..50_000, 1..20),
        release_extra in 0_u64..50_000,
    ) {
        let mut quota = AccountStorageQuota::new(max_bytes);
        prop_assert_eq!(quota.max_bytes(), max_bytes);

        let mut expected_total = 0_u64;
        for bytes in charges {
            let res = quota.try_charge(&account, bytes);
            if let Some(next) = expected_total.checked_add(bytes)
                && next <= max_bytes
            {
                prop_assert_eq!(res, Ok(()));
                expected_total = next;
            } else {
                prop_assert_eq!(
                    res,
                    Err(AccountStorageRefusal {
                        account: account.clone(),
                        limit_bytes: max_bytes,
                        charged_bytes: expected_total,
                        requested_bytes: bytes,
                    })
                );
            }
            prop_assert_eq!(quota.charged_by(&account), expected_total);
            prop_assert_eq!(quota.total_charged_bytes(), expected_total);
            prop_assert_eq!(
                quota.remaining_bytes_for(&account),
                Some(max_bytes.saturating_sub(expected_total))
            );
            prop_assert_eq!(quota.account_count(), usize::from(expected_total > 0));
        }

        // Releasing >= charged saturates at 0 and prunes the account.
        quota.release(&account, expected_total.saturating_add(release_extra));
        prop_assert_eq!(quota.charged_by(&account), 0);
        prop_assert_eq!(quota.account_count(), 0);
        prop_assert_eq!(quota.total_charged_bytes(), 0);

        // Unbounded ledger still refuses u64 overflow atomically.
        let mut unbounded = AccountStorageQuota::new(0);
        prop_assert_eq!(unbounded.remaining_bytes_for(&account), None);
        let Ok(()) = unbounded.try_charge(&account, u64::MAX - 5) else {
            return Err(TestCaseError::fail("initial unbounded charge failed"));
        };
        let overflow_res = unbounded.try_charge(&account, 10);
        prop_assert_eq!(
            overflow_res,
            Err(AccountStorageRefusal {
                account: account.clone(),
                limit_bytes: 0,
                charged_bytes: u64::MAX - 5,
                requested_bytes: 10,
            })
        );
        prop_assert_eq!(unbounded.charged_by(&account), u64::MAX - 5);
    }

    /// `resolve_charge_account` follows the exact 4-step precedence order:
    /// 1. explicit `config.account` override
    /// 2. `ChargeMode::Creator` -> recorded `creator` or `CreatorNotRecorded`
    /// 3. `ChargeMode::Caller` -> `caller` when present
    /// 4. fallback to `world` bucket when no caller identity exists
    #[test]
    fn resolve_charge_account_precedence_and_registry_json_roundtrip(
        world in arb_id(),
        override_acct in prop::option::of(arb_id()),
        mode in arb_mode(),
        creator in prop::option::of(arb_id()),
        caller in prop::option::of(arb_id()),
    ) {
        let config = WorldChargeConfig {
            account: override_acct.clone(),
            mode,
        };

        let resolved = resolve_charge_account(&world, &config, creator.as_deref(), caller.as_deref());
        if let Some(explicit) = &override_acct {
            let ok_val = resolved.ok();
            prop_assert_eq!(ok_val.as_deref(), Some(explicit.as_str()));
        } else if mode == ChargeMode::Creator {
            match &creator {
                Some(c) => {
                    let ok_val = resolved.ok();
                    prop_assert_eq!(ok_val.as_deref(), Some(c.as_str()))
                }
                None => prop_assert!(matches!(
                    resolved,
                    Err(ChargeResolutionError::CreatorNotRecorded { world: ref w }) if w == &world
                ), "expected CreatorNotRecorded for the world"),
            }
        } else if let Some(c) = &caller {
            let ok_val = resolved.ok();
            prop_assert_eq!(ok_val.as_deref(), Some(c.as_str()));
        } else {
            let ok_val = resolved.ok();
            prop_assert_eq!(ok_val.as_deref(), Some(world.as_str()));
        }

        // WorldAccountRegistry JSON round-trip and accessor consistency.
        let mut reg = WorldAccountRegistry::new();
        prop_assert!(reg.is_empty());
        reg.insert(world.clone(), config.clone());
        prop_assert_eq!(reg.len(), 1);
        prop_assert_eq!(reg.config_for(&world), Some(&config));
        prop_assert_eq!(reg.account_for(&world), override_acct.as_deref());

        let Ok(json) = serde_json::to_string(&reg) else {
            return Err(TestCaseError::fail("serialize WorldAccountRegistry failed"));
        };
        let Ok(parsed) = WorldAccountRegistry::from_json_str(&json) else {
            return Err(TestCaseError::fail("WorldAccountRegistry::from_json_str failed"));
        };
        prop_assert_eq!(parsed, reg);

        // Unknown top-level field must be rejected (`deny_unknown_fields`).
        let mut bad_map = BTreeMap::new();
        bad_map.insert("unknown_top_level_key", 1_u32);
        let Ok(bad_json) = serde_json::to_string(&bad_map) else {
            return Err(TestCaseError::fail("serialize bad_map failed"));
        };
        prop_assert!(WorldAccountRegistry::from_json_str(&bad_json).is_err());
    }
}
