//! Property-based tests for `id_worlds::instance_persistence` (ownership scope invariants, pool-class conversion, hosted backup URL validation, and receipt serde).

use id_caps::lease_policy::OwnershipScope;
use id_core::game_persistence::InstancePersistencePolicy;
use id_worlds::instance_persistence::{
    HostedBackupPushReceipt, assert_policy_ownership_invariant, policy_durability_ownership_scope,
    policy_to_pool_class, pool_class_to_default_policy, validate_hosted_backup_url,
};
use id_worlds::instance_pool::InstancePersistenceClass;
use proptest::prelude::*;

proptest! {
    #[test]
    fn ownership_scope_invariant_holds_for_all_policy_variants(
        autosave_interval_ms in 1u64..=3_600_000,
        autosave_every_ticks in 1u64..=10_000,
        keep_latest_checkpoints in 1u32..=100,
        pinned_by in any::<[u8; 32]>(),
        pin_reason in "[a-zA-Z0-9_-]{1,32}",
    ) {
        let ephemeral = InstancePersistencePolicy::default_ephemeral();
        prop_assert_eq!(
            policy_durability_ownership_scope(&ephemeral),
            OwnershipScope::WorldSession
        );
        prop_assert!(assert_policy_ownership_invariant(&ephemeral).is_ok());

        let auto_saved = InstancePersistencePolicy::AutoSaved {
            autosave_every_ticks,
            autosave_interval_ms,
            keep_latest_checkpoints,
            keep_replay: true,
            backup_to_hosted: false,
            retention_grace_ms: 60_000,
        };
        prop_assert_eq!(
            policy_durability_ownership_scope(&auto_saved),
            OwnershipScope::LocalOwner
        );
        prop_assert!(assert_policy_ownership_invariant(&auto_saved).is_ok());

        let pinned = InstancePersistencePolicy::PinnedPermanent {
            pin_reason,
            pinned_by,
            preserve_full_replay: true,
            preserve_all_checkpoints: true,
            replicate_to_hosted: true,
        };
        prop_assert_eq!(
            policy_durability_ownership_scope(&pinned),
            OwnershipScope::LocalOwner
        );
        prop_assert!(assert_policy_ownership_invariant(&pinned).is_ok());
    }

    #[test]
    fn policy_and_pool_class_roundtrip_preserves_durability_class(
        instance_id in "[a-zA-Z0-9_-]{1,24}",
        checkpoint_secs in 0u64..=86_400,
        pinned_by in any::<[u8; 32]>(),
    ) {
        let eph_class = InstancePersistenceClass::Ephemeral;
        let eph_policy = pool_class_to_default_policy(&eph_class, pinned_by);
        prop_assert_eq!(
            policy_to_pool_class(&eph_policy, &instance_id),
            InstancePersistenceClass::Ephemeral
        );

        let auto_class = InstancePersistenceClass::AutoSaved {
            checkpoint_interval_secs: checkpoint_secs,
        };
        let auto_policy = pool_class_to_default_policy(&auto_class, pinned_by);
        let back_auto = policy_to_pool_class(&auto_policy, &instance_id);
        prop_assert_eq!(
            back_auto,
            InstancePersistenceClass::AutoSaved {
                checkpoint_interval_secs: checkpoint_secs.max(1),
            }
        );

        let pin_class = InstancePersistenceClass::PinnedPermanent {
            gc_pin_id: format!("pin-{instance_id}"),
            lease_id: None,
        };
        let pin_policy = pool_class_to_default_policy(&pin_class, pinned_by);
        match policy_to_pool_class(&pin_policy, &instance_id) {
            InstancePersistenceClass::PinnedPermanent {
                gc_pin_id,
                lease_id,
            } => {
                prop_assert_eq!(gc_pin_id, format!("permanent:{instance_id}"));
                prop_assert_eq!(lease_id, None);
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected PinnedPermanent, got {other:?}"
                )));
            }
        }
    }

    #[test]
    fn validate_hosted_backup_url_accepts_https_and_loopback_http(
        host in "[a-z][a-z0-9-]{0,15}\\.[a-z]{2,6}",
        port in prop::option::of(1024u16..=65535),
        slashes in 0usize..=3,
    ) {
        let trailing = "/".repeat(slashes);
        let https_raw = match port {
            Some(p) => format!("https://{host}:{p}{trailing}"),
            None => format!("https://{host}{trailing}"),
        };
        let normalized = validate_hosted_backup_url(&https_raw)
            .map_err(|err| TestCaseError::fail(format!("valid https rejected: {err}")))?;
        prop_assert!(!normalized.ends_with('/'));

        for loopback in ["http://localhost:8080", "http://127.0.0.1:9000", "http://[::1]:8443"] {
            prop_assert!(validate_hosted_backup_url(loopback).is_ok());
        }
    }

    #[test]
    fn validate_hosted_backup_url_rejects_cleartext_non_loopback_creds_and_queries(
        host in "[a-z][a-z0-9-]{1,12}\\.[a-z]{2,5}",
        user in "[a-z]{1,8}",
        query in "[a-z0-9=]{1,12}",
    ) {
        let cleartext_url = format!("http://{host}");
        prop_assert!(validate_hosted_backup_url(&cleartext_url).is_err(), "cleartext url accepted");
        let creds_url = format!("https://{user}:secret@{host}");
        prop_assert!(validate_hosted_backup_url(&creds_url).is_err(), "url with credentials accepted");
        let query_url = format!("https://{host}?{query}");
        prop_assert!(validate_hosted_backup_url(&query_url).is_err(), "url with query accepted");
        let frag_url = format!("https://{host}#frag");
        prop_assert!(validate_hosted_backup_url(&frag_url).is_err(), "url with fragment accepted");
        let ftp_url = format!("ftp://{host}");
        prop_assert!(validate_hosted_backup_url(&ftp_url).is_err(), "ftp url accepted");
        let bad_url = format!("https://{host}\\bad");
        prop_assert!(validate_hosted_backup_url(&bad_url).is_err(), "url with backslash accepted");
        prop_assert!(validate_hosted_backup_url("   ").is_err());
    }

    #[test]
    fn hosted_backup_push_receipt_json_roundtrip_and_deny_unknown(
        backup_id in "[a-zA-Z0-9_-]{1,24}",
        manifest_digest in "[0-9a-f]{64}",
        archive_blake3 in "[0-9a-f]{64}",
        archive_bytes in any::<u64>(),
    ) {
        let receipt = HostedBackupPushReceipt {
            backup_id,
            manifest_digest,
            archive_blake3,
            archive_bytes,
            custody: None,
        };
        let json = serde_json::to_string(&receipt)
            .map_err(|err| TestCaseError::fail(format!("serialize failed: {err}")))?;
        let decoded: HostedBackupPushReceipt = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("deserialize failed: {err}")))?;
        prop_assert_eq!(decoded, receipt);

        let with_extra = format!("{},\"unexpected\":1}}", &json[..json.len() - 1]);
        prop_assert!(serde_json::from_str::<HostedBackupPushReceipt>(&with_extra).is_err());
    }
}
