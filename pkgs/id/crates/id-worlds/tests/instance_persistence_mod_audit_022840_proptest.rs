//! Property-based audit tests for `id_worlds::instance_persistence` core contracts.
//!
//! Producer run: `20261228-022840` (`Gemini`, generic runtime name only).
//! Verifies Pass 4 ownership-scope invariants, bidirectional policy/pool-class
//! conversions, and fail-closed TLS validation in `validate_hosted_backup_url`.

use id_caps::lease_policy::OwnershipScope;
use id_core::game_persistence::InstancePersistencePolicy;
use id_worlds::instance_persistence::{
    assert_policy_ownership_invariant, policy_durability_ownership_scope, policy_to_pool_class,
    pool_class_to_default_policy, validate_hosted_backup_url,
};
use id_worlds::instance_pool::InstancePersistenceClass;
use proptest::prelude::*;

fn pool_class_strategy() -> impl Strategy<Value = InstancePersistenceClass> {
    prop_oneof![
        Just(InstancePersistenceClass::Ephemeral),
        any::<u64>().prop_map(|checkpoint_interval_secs| {
            InstancePersistenceClass::AutoSaved {
                checkpoint_interval_secs,
            }
        }),
        ("[a-zA-Z0-9 _-]{0,24}", prop::option::of("[a-z0-9-]{1,16}")).prop_map(
            |(gc_pin_id, lease_id)| InstancePersistenceClass::PinnedPermanent {
                gc_pin_id,
                lease_id,
            }
        ),
    ]
}

proptest! {
    /// Converting any `InstancePersistenceClass` via `pool_class_to_default_policy`
    /// produces a policy that satisfies the Pass 4 ownership invariant, maps
    /// `Ephemeral` to `WorldSession` and `AutoSaved`/`PinnedPermanent` to
    /// non-expiring `LocalOwner`, and round-trips its class kind through
    /// `policy_to_pool_class`.
    #[test]
    fn prop_policy_class_bridge_and_ownership_invariant(
        class in pool_class_strategy(),
        pinned_by in any::<[u8; 32]>(),
        instance_id in "[a-z0-9-]{1,20}",
    ) {
        let policy = pool_class_to_default_policy(&class, pinned_by);
        prop_assert!(assert_policy_ownership_invariant(&policy).is_ok());

        let scope = policy_durability_ownership_scope(&policy);
        let mapped_back = policy_to_pool_class(&policy, &instance_id);

        match (&class, &policy, &mapped_back) {
            (
                InstancePersistenceClass::Ephemeral,
                InstancePersistencePolicy::Ephemeral { .. },
                InstancePersistenceClass::Ephemeral,
            ) => {
                prop_assert_eq!(scope, OwnershipScope::WorldSession);
            }
            (
                InstancePersistenceClass::AutoSaved { checkpoint_interval_secs },
                InstancePersistencePolicy::AutoSaved { autosave_interval_ms, .. },
                InstancePersistenceClass::AutoSaved {
                    checkpoint_interval_secs: back_secs,
                },
            ) => {
                prop_assert_eq!(scope, OwnershipScope::LocalOwner);
                let expected_ms = (*checkpoint_interval_secs).max(1).saturating_mul(1_000);
                prop_assert_eq!(*autosave_interval_ms, expected_ms);
                prop_assert_eq!(*back_secs, (expected_ms / 1_000).max(1));
            }
            (
                InstancePersistenceClass::PinnedPermanent { gc_pin_id, .. },
                InstancePersistencePolicy::PinnedPermanent {
                    pin_reason,
                    pinned_by: actual_actor,
                    ..
                },
                InstancePersistenceClass::PinnedPermanent {
                    gc_pin_id: back_pin,
                    lease_id,
                },
            ) => {
                prop_assert_eq!(scope, OwnershipScope::LocalOwner);
                if pinned_by == [0u8; 32] {
                    prop_assert_eq!(*actual_actor, [1u8; 32]);
                } else {
                    prop_assert_eq!(*actual_actor, pinned_by);
                }
                if gc_pin_id.trim().is_empty() {
                    prop_assert_eq!(pin_reason.as_str(), "pool-pinned-permanent");
                } else {
                    prop_assert_eq!(pin_reason, gc_pin_id);
                }
                prop_assert_eq!(back_pin, &format!("permanent:{instance_id}"));
                prop_assert_eq!(*lease_id, None);
            }
            _ => {
                return Err(TestCaseError::fail("policy/class variant drifted across conversion"));
            }
        }
    }

    /// `validate_hosted_backup_url` accepts `https://` URLs and loopback
    /// `http://` URLs (`localhost`, `127.0.0.1`, `[::1]`) while trimming
    /// trailing slashes.
    #[test]
    fn prop_validate_hosted_backup_url_accepts_https_and_loopback(
        label in "[a-z][a-z0-9]{0,12}",
        path in "[a-z0-9/_-]{0,20}",
        slashes in 0usize..4usize,
        port in 1024u16..65535u16,
        loopback_idx in 0usize..3usize,
    ) {
        let trailing = "/".repeat(slashes);
        let clean_path = path.trim_matches('/');
        let https_url = if clean_path.is_empty() {
            format!("https://{label}.example.com{trailing}")
        } else {
            format!("https://{label}.example.com/{clean_path}{trailing}")
        };
        let Ok(norm_https) = validate_hosted_backup_url(&https_url) else {
            return Err(TestCaseError::fail("valid https URL was rejected"));
        };
        prop_assert!(!norm_https.ends_with('/'));

        let loopback_hosts = ["localhost", "127.0.0.1", "[::1]"];
        let host = loopback_hosts[loopback_idx];
        let http_url = format!("http://{host}:{port}{trailing}");
        let Ok(norm_http) = validate_hosted_backup_url(&http_url) else {
            return Err(TestCaseError::fail("valid loopback http URL was rejected"));
        };
        prop_assert!(!norm_http.ends_with('/'));
    }

    /// `validate_hosted_backup_url` fails closed on non-loopback `http://`,
    /// embedded credentials, query strings, fragments, backslashes, and
    /// non-HTTP(S) schemes.
    #[test]
    fn prop_validate_hosted_backup_url_rejects_insecure_and_malformed(
        label in "[a-z][a-z0-9]{0,12}",
        secret in "[a-z0-9]{1,8}",
    ) {
        let non_loopback_http = format!("http://{label}.example.com");
        prop_assert!(validate_hosted_backup_url(&non_loopback_http).is_err());

        let with_creds = format!("https://user:{secret}@{label}.example.com");
        prop_assert!(validate_hosted_backup_url(&with_creds).is_err());

        let with_query = format!("https://{label}.example.com/api?token={secret}");
        prop_assert!(validate_hosted_backup_url(&with_query).is_err());

        let with_fragment = format!("https://{label}.example.com/api#{secret}");
        prop_assert!(validate_hosted_backup_url(&with_fragment).is_err());

        let with_backslash = format!("https://{label}.example.com\\{secret}");
        prop_assert!(validate_hosted_backup_url(&with_backslash).is_err());

        let ftp_scheme = format!("ftp://{label}.example.com");
        prop_assert!(validate_hosted_backup_url(&ftp_scheme).is_err());
    }
}
