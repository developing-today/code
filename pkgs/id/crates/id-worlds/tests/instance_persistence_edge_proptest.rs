//! Property-based edge-case tests for `id_worlds::instance_persistence`
//! policy/pool-class conversions, local-first ownership invariants, and hosted backup URL validation.

use id_worlds::instance_persistence::{
    assert_policy_ownership_invariant, policy_durability_ownership_scope, policy_to_pool_class,
    pool_class_to_default_policy, validate_hosted_backup_url,
};
use id_worlds::instance_pool::InstancePersistenceClass;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn pool_class_policy_conversions_preserve_ownership_invariant(
        interval_secs in 0u64..100_000u64,
        pin_id in "[a-z0-9_-]{0,16}",
        instance_id in "[a-z0-9_-]{1,16}",
        pinned_by in any::<[u8; 32]>(),
    ) {
        let classes = [
            InstancePersistenceClass::Ephemeral,
            InstancePersistenceClass::AutoSaved {
                checkpoint_interval_secs: interval_secs,
            },
            InstancePersistenceClass::PinnedPermanent {
                gc_pin_id: pin_id,
                lease_id: None,
            },
        ];

        for class in &classes {
            let policy = pool_class_to_default_policy(class, pinned_by);
            prop_assert!(assert_policy_ownership_invariant(&policy).is_ok());

            let scope = policy_durability_ownership_scope(&policy);
            let round_tripped = policy_to_pool_class(&policy, &instance_id);
            prop_assert_eq!(round_tripped.kind_str(), class.kind_str());
            prop_assert_eq!(
                round_tripped.is_pinned_permanent(),
                class.is_pinned_permanent()
            );

            match class {
                InstancePersistenceClass::Ephemeral => {
                    prop_assert!(scope.require_lease_domain().is_ok());
                }
                InstancePersistenceClass::AutoSaved { .. } => {
                    prop_assert!(scope.require_lease_domain().is_err());
                    if let InstancePersistenceClass::AutoSaved {
                        checkpoint_interval_secs: rt_secs,
                    } = round_tripped
                    {
                        prop_assert_eq!(rt_secs, interval_secs.max(1));
                    }
                }
                InstancePersistenceClass::PinnedPermanent { .. } => {
                    prop_assert!(scope.require_lease_domain().is_err());
                    if let InstancePersistenceClass::PinnedPermanent {
                        gc_pin_id,
                        lease_id,
                    } = round_tripped
                    {
                        prop_assert_eq!(gc_pin_id, format!("permanent:{instance_id}"));
                        prop_assert!(lease_id.is_none());
                    }
                }
            }
        }
    }

    #[test]
    fn validate_hosted_backup_url_accepts_https_and_loopback_http(
        host in r"[a-z][a-z0-9-]{1,12}\.[a-z]{2,6}",
        path_seg in "[a-z0-9_-]{1,12}",
        port in 1024u16..65000u16,
    ) {
        let https_url = format!("  https://{host}/{path_seg}/  ");
        let res = validate_hosted_backup_url(&https_url);
        prop_assert_eq!(res.ok(), Some(format!("https://{host}/{path_seg}")));

        for loopback in ["localhost", "127.0.0.1", "[::1]"] {
            let http_loopback = format!("http://{loopback}:{port}/{path_seg}/");
            let loop_res = validate_hosted_backup_url(&http_loopback);
            prop_assert_eq!(
                loop_res.ok(),
                Some(format!("http://{loopback}:{port}/{path_seg}"))
            );
        }

        // Non-loopback cleartext http:// is strictly forbidden
        let cleartext_remote = format!("http://{host}/{path_seg}");
        prop_assert!(validate_hosted_backup_url(&cleartext_remote).is_err());
    }

    #[test]
    fn validate_hosted_backup_url_rejects_credentials_queries_fragments_and_bad_schemes(
        host in r"[a-z][a-z0-9-]{1,12}\.[a-z]{2,6}",
        token in "[a-z0-9]{1,8}",
    ) {
        let bad_urls = [
            String::new(),
            "   ".to_owned(),
            format!("https://user:pass@{host}/backup"),
            format!("https://{host}/backup?k={token}"),
            format!("https://{host}/backup#{token}"),
            format!(r"https://{host}\backup"),
            format!("ftp://{host}/backup"),
            format!("file:///{token}"),
        ];
        for bad in &bad_urls {
            prop_assert!(validate_hosted_backup_url(bad).is_err());
        }
    }
}
