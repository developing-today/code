//! Deep edge-case property-based tests for [`id_worlds::account_charge`].
//!
//! Exercises zero-byte storage charge semantics at capacity, multi-account
//! `total_charged_bytes` saturation, unbounded `AccountWorldQuota::new(0)`
//! behavior, nested `WorldChargeConfig` `deny_unknown_fields` / defaults /
//! `skip_serializing_if`, missing-file `load_json` erroring, and `Display`
//! formatting for all refusal/resolution error types.

use std::path::Path;

use id_worlds::account_charge::{
    AccountStorageQuota, AccountStorageRefusal, AccountWorldQuota, AccountWorldRefusal, ChargeMode,
    ChargeResolutionError, WorldAccountRegistry, WorldChargeConfig, resolve_charge_account,
};
use proptest::prelude::*;

fn arb_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,14}"
}

proptest! {
    #[test]
    fn zero_byte_charges_do_not_create_empty_accounts_and_succeed_at_full_capacity(
        limit in 1_u64..10_000,
        acct in arb_id(),
        other in arb_id(),
    ) {
        prop_assume!(acct != other);
        let mut quota = AccountStorageQuota::new(limit);

        // Zero-byte charge on fresh account succeeds and leaves account_count == 0.
        prop_assert_eq!(quota.try_charge(&acct, 0), Ok(()));
        prop_assert_eq!(quota.charged_by(&acct), 0);
        prop_assert_eq!(quota.account_count(), 0);
        prop_assert_eq!(quota.total_charged_bytes(), 0);

        // Fill account to exact limit, then charge 0 bytes: must still succeed.
        prop_assert_eq!(quota.try_charge(&acct, limit), Ok(()));
        prop_assert_eq!(quota.account_count(), 1);
        prop_assert_eq!(quota.remaining_bytes_for(&acct), Some(0));
        prop_assert_eq!(quota.try_charge(&acct, 0), Ok(()));
        prop_assert_eq!(quota.charged_by(&acct), limit);

        // Releasing from an uncharged account changes nothing.
        quota.release(&other, limit);
        prop_assert_eq!(quota.account_count(), 1);
        prop_assert_eq!(quota.charged_by(&acct), limit);

        // Refusal Display names the account, charged bytes, limit, and requested bytes.
        let refusal = AccountStorageRefusal {
            account: acct.clone(),
            limit_bytes: limit,
            charged_bytes: limit,
            requested_bytes: 1,
        };
        let rendered = refusal.to_string();
        prop_assert!(rendered.contains(&acct));
        prop_assert!(rendered.contains(&limit.to_string()));
    }

    #[test]
    fn unbounded_ledgers_saturate_total_charged_bytes_and_never_cap_distinct_worlds(
        acct_a in arb_id(),
        acct_b in arb_id(),
        extra in 1_u64..1_000_000,
        worlds in prop::collection::btree_set(arb_id(), 1..12),
    ) {
        prop_assume!(acct_a != acct_b);

        // Multi-account unbounded storage saturates total_charged_bytes at u64::MAX without panic.
        let mut storage = AccountStorageQuota::new(0);
        let half_plus = (u64::MAX / 2).saturating_add(extra);
        prop_assert_eq!(storage.try_charge(&acct_a, half_plus), Ok(()));
        prop_assert_eq!(storage.try_charge(&acct_b, half_plus), Ok(()));
        prop_assert_eq!(storage.account_count(), 2);
        prop_assert_eq!(storage.total_charged_bytes(), u64::MAX);
        prop_assert_eq!(storage.remaining_bytes_for(&acct_a), None);

        // Releasing acct_a leaves acct_b intact.
        storage.release(&acct_a, half_plus);
        prop_assert_eq!(storage.account_count(), 1);
        prop_assert_eq!(storage.charged_by(&acct_b), half_plus);
        prop_assert_eq!(storage.total_charged_bytes(), half_plus);

        // Unbounded world quota accepts all distinct worlds and reports None remaining.
        let mut world_quota = AccountWorldQuota::new(0);
        prop_assert_eq!(world_quota.max_worlds(), 0);
        prop_assert_eq!(world_quota.remaining_for(&acct_a), None);
        for w in &worlds {
            prop_assert_eq!(world_quota.try_acquire(&acct_a, w), Ok(true));
            prop_assert_eq!(world_quota.try_acquire(&acct_a, w), Ok(false));
        }
        prop_assert_eq!(world_quota.total_held(), worlds.len());

        // Refusal Display names the account and limit.
        let wref = AccountWorldRefusal {
            account: acct_a.clone(),
            limit: 3,
            held: 3,
        };
        let rendered = wref.to_string();
        prop_assert!(rendered.contains(&acct_a));
        prop_assert!(rendered.contains('3'));
    }

    #[test]
    fn registry_serde_defaults_nested_unknown_fields_and_error_display(
        world in arb_id(),
        extra_key in "[a-z]{5,10}",
    ) {
        prop_assume!(extra_key != "account" && extra_key != "mode" && extra_key != "worlds");

        // Empty JSON object defaults to empty registry.
        let empty = WorldAccountRegistry::from_json_str("{}")
            .map_err(|e| TestCaseError::fail(format!("empty json failed: {e}")))?;
        prop_assert!(empty.is_empty());
        prop_assert_eq!(empty.len(), 0);

        // Empty per-world config defaults to account=None, mode=Caller and omits "account" on re-serialize.
        let default_world_json = format!(r#"{{"worlds": {{"{world}": {{}}}}}}"#);
        let reg = WorldAccountRegistry::from_json_str(&default_world_json)
            .map_err(|e| TestCaseError::fail(format!("default world json failed: {e}")))?;
        prop_assert_eq!(
            reg.config_for(&world),
            Some(&WorldChargeConfig {
                account: None,
                mode: ChargeMode::Caller,
            })
        );
        let re_encoded = serde_json::to_string(&reg)
            .map_err(|e| TestCaseError::fail(format!("serialize reg: {e}")))?;
        prop_assert!(!re_encoded.contains("\"account\""));

        // Nested unknown field inside WorldChargeConfig is rejected.
        let bad_nested = format!(r#"{{"worlds": {{"{world}": {{"{extra_key}": true}}}}}}"#);
        prop_assert!(WorldAccountRegistry::from_json_str(&bad_nested).is_err());

        // Uppercase mode string is rejected (serde rename_all = "lowercase").
        let bad_case = format!(r#"{{"worlds": {{"{world}": {{"mode": "Creator"}}}}}}"#);
        prop_assert!(WorldAccountRegistry::from_json_str(&bad_case).is_err());

        // CreatorNotRecorded Display names the world.
        let cfg = WorldChargeConfig {
            account: None,
            mode: ChargeMode::Creator,
        };
        let err = resolve_charge_account(&world, &cfg, None, Some("caller-1"));
        match err {
            Err(ChargeResolutionError::CreatorNotRecorded { world: w }) => {
                prop_assert_eq!(&w, &world);
                let msg = ChargeResolutionError::CreatorNotRecorded { world: w }.to_string();
                prop_assert!(msg.contains(&world));
            }
            Ok(other) => {
                return Err(TestCaseError::fail(format!("expected error, got Ok({other})")));
            }
        }
    }
}

#[test]
fn load_json_on_missing_path_returns_error() {
    let missing = Path::new("/nonexistent/id-worlds-account-charge-registry-test.json");
    assert!(WorldAccountRegistry::load_json(missing).is_err());
}
