//! Property-based tests for [`id_worlds::account_charge`] charge resolution
//! precedence, registry JSON round-trips, and world/storage quota ledgers.
//!
//! Refs #20785.

use id_worlds::account_charge::{
    AccountStorageQuota, AccountStorageRefusal, AccountWorldQuota, AccountWorldRefusal,
    ChargeMode, ChargeResolutionError, WorldAccountRegistry, WorldChargeConfig,
    resolve_charge_account,
};
use proptest::prelude::*;

fn arb_charge_mode() -> impl Strategy<Value = ChargeMode> {
    prop_oneof![Just(ChargeMode::Caller), Just(ChargeMode::Creator)]
}

proptest! {
    #[test]
    fn resolve_charge_account_enforces_four_tier_precedence(
        world in "[a-z0-9_-]{1,16}",
        explicit_account in prop::option::of("[a-z0-9_-]{1,16}"),
        mode in arb_charge_mode(),
        creator in prop::option::of("[a-z0-9_-]{1,16}"),
        caller in prop::option::of("[a-z0-9_-]{1,16}"),
    ) {
        let config = WorldChargeConfig {
            account: explicit_account.clone(),
            mode,
        };
        let resolved = resolve_charge_account(
            &world,
            &config,
            creator.as_deref(),
            caller.as_deref(),
        );
        match (&explicit_account, mode, &creator, &caller) {
            (Some(acc), _, _, _) => match resolved {
                Ok(out) => prop_assert_eq!(out, acc.as_str()),
                Err(err) => prop_assert!(false, "explicit account must win, got {err}"),
            },
            (None, ChargeMode::Creator, Some(cr), _) => match resolved {
                Ok(out) => prop_assert_eq!(out, cr.as_str()),
                Err(err) => prop_assert!(false, "creator mode with creator must succeed, got {err}"),
            },
            (None, ChargeMode::Creator, None, _) => match resolved {
                Err(ChargeResolutionError::CreatorNotRecorded { world: err_world }) => {
                    prop_assert_eq!(err_world, world);
                }
                Ok(out) => prop_assert!(
                    false,
                    "creator mode without creator must not fall through, got {out}"
                ),
            },
            (None, ChargeMode::Caller, _, Some(cl)) => match resolved {
                Ok(out) => prop_assert_eq!(out, cl.as_str()),
                Err(err) => prop_assert!(false, "caller mode with caller must succeed, got {err}"),
            },
            (None, ChargeMode::Caller, _, None) => match resolved {
                Ok(out) => prop_assert_eq!(out, world.as_str()),
                Err(err) => prop_assert!(false, "caller mode without caller must fall back to world, got {err}"),
            },
        }
    }

    #[test]
    fn registry_json_round_trip_preserves_entries(
        entries in prop::collection::btree_map(
            "[a-z0-9_-]{1,12}",
            (prop::option::of("[a-z0-9_-]{1,12}"), arb_charge_mode()),
            0..8,
        )
    ) {
        let mut reg = WorldAccountRegistry::new();
        for (world, (account, mode)) in &entries {
            reg.insert(
                world.clone(),
                WorldChargeConfig {
                    account: account.clone(),
                    mode: *mode,
                },
            );
        }
        prop_assert_eq!(reg.len(), entries.len());
        prop_assert_eq!(reg.is_empty(), entries.is_empty());

        let json = match serde_json::to_string(&reg) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "serialize registry failed: {err}");
                return Ok(());
            }
        };
        let parsed = match WorldAccountRegistry::from_json_str(&json) {
            Ok(p) => p,
            Err(err) => {
                prop_assert!(false, "parse registry failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(&parsed, &reg);
        for (world, (account, _)) in &entries {
            prop_assert_eq!(parsed.account_for(world), account.as_deref());
        }
    }

    #[test]
    fn account_world_quota_enforces_cap_idempotency_and_release(
        max_worlds in 1u32..=6u32,
        extra_worlds in 1u32..=4u32,
    ) {
        let mut quota = AccountWorldQuota::new(max_worlds);
        prop_assert_eq!(quota.max_worlds(), max_worlds);
        prop_assert_eq!(quota.remaining_for("acct"), Some(max_worlds));

        for i in 0..max_worlds {
            let w = format!("w-{i}");
            prop_assert_eq!(quota.try_acquire("acct", &w), Ok(true));
            // Re-acquiring an already held world is idempotent even at limit.
            prop_assert_eq!(quota.try_acquire("acct", &w), Ok(false));
        }
        prop_assert_eq!(quota.held_by("acct"), max_worlds);
        prop_assert_eq!(quota.remaining_for("acct"), Some(0));
        prop_assert_eq!(quota.account_count(), 1);

        for j in 0..extra_worlds {
            let overflow_world = format!("overflow-{j}");
            prop_assert_eq!(
                quota.try_acquire("acct", &overflow_world),
                Err(AccountWorldRefusal {
                    account: "acct".to_owned(),
                    limit: max_worlds,
                    held: max_worlds,
                })
            );
            prop_assert!(!quota.contains("acct", &overflow_world));
            prop_assert_eq!(quota.held_by("acct"), max_worlds);
        }

        for i in 0..max_worlds {
            quota.release("acct", &format!("w-{i}"));
        }
        prop_assert_eq!(quota.held_by("acct"), 0);
        prop_assert_eq!(quota.account_count(), 0);
        prop_assert_eq!(quota.total_held(), 0);
    }

    #[test]
    fn account_storage_quota_enforces_bounds_overflow_and_saturating_release(
        max_bytes in 1u64..=1_000_000u64,
        first_charge in 0u64..=1_200_000u64,
        release_bytes in 0u64..=1_200_000u64,
    ) {
        let mut quota = AccountStorageQuota::new(max_bytes);
        prop_assert_eq!(quota.max_bytes(), max_bytes);
        prop_assert_eq!(quota.remaining_bytes_for("acct"), Some(max_bytes));

        let res = quota.try_charge("acct", first_charge);
        if first_charge <= max_bytes {
            prop_assert_eq!(res, Ok(()));
            prop_assert_eq!(quota.charged_by("acct"), first_charge);
            prop_assert_eq!(
                quota.remaining_bytes_for("acct"),
                Some(max_bytes - first_charge)
            );
            prop_assert_eq!(quota.total_charged_bytes(), first_charge);
        } else {
            prop_assert_eq!(
                res,
                Err(AccountStorageRefusal {
                    account: "acct".to_owned(),
                    limit_bytes: max_bytes,
                    charged_bytes: 0,
                    requested_bytes: first_charge,
                })
            );
            prop_assert_eq!(quota.charged_by("acct"), 0);
            prop_assert_eq!(quota.account_count(), 0);
        }

        let before = quota.charged_by("acct");
        quota.release("acct", release_bytes);
        let expected_after = before.saturating_sub(release_bytes);
        prop_assert_eq!(quota.charged_by("acct"), expected_after);
        prop_assert_eq!(quota.account_count(), usize::from(expected_after > 0));

        // Even unbounded (max_bytes == 0) refuses u64 overflow cleanly.
        let mut unbounded = AccountStorageQuota::new(0);
        prop_assert_eq!(unbounded.remaining_bytes_for("acct"), None);
        prop_assert_eq!(unbounded.try_charge("acct", u64::MAX), Ok(()));
        prop_assert_eq!(
            unbounded.try_charge("acct", 1),
            Err(AccountStorageRefusal {
                account: "acct".to_owned(),
                limit_bytes: 0,
                charged_bytes: u64::MAX,
                requested_bytes: 1,
            })
        );
        prop_assert_eq!(unbounded.charged_by("acct"), u64::MAX);
    }
}
