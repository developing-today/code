//! Property-based invariants for `id_worlds::instance_persistence` (Wave 216).
//!
//! Exercises Pass 4 durability ownership invariants, `InstancePersistenceClass`
//! saturation and fallback conversions, per-instance `AutoSaveScheduler`
//! `WriteEpoch` fencing isolation, `validate_hosted_backup_url` /
//! `HostedBackupSyncClient` fail-closed TLS & loopback enforcement, and
//! `HostedBackupPushReceipt` strict JSON round-trips.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_caps::lease_policy::{LeasePolicyError, OwnershipScope};
use id_core::game_persistence::{GamePersistenceError, InstancePersistencePolicy};
use id_worlds::instance_persistence::{
    AutoSaveScheduler, HostedBackupPushReceipt, HostedBackupSyncClient, WorldPersistenceError,
    assert_policy_ownership_invariant, policy_durability_ownership_scope, policy_to_pool_class,
    pool_class_to_default_policy, validate_hosted_backup_url,
};
use id_worlds::instance_pool::InstancePersistenceClass;
use proptest::prelude::*;

fn autosaved_policy_strategy() -> impl Strategy<Value = InstancePersistencePolicy> {
    (
        0_u64..=100_000,
        prop_oneof![
            0_u64..=2_500,
            1_000_u64..=86_400_000,
            Just(u64::MAX),
        ],
        1_u32..=64,
        any::<bool>(),
        any::<bool>(),
        0_u64..=300_000,
    )
        .prop_map(
            |(every, interval_ms, keep, keep_replay, backup, grace)| {
                InstancePersistencePolicy::AutoSaved {
                    autosave_every_ticks: every,
                    autosave_interval_ms: interval_ms,
                    keep_latest_checkpoints: keep,
                    keep_replay,
                    backup_to_hosted: backup,
                    retention_grace_ms: grace,
                }
            },
        )
}

fn pinned_policy_strategy() -> impl Strategy<Value = InstancePersistencePolicy> {
    (
        "[a-zA-Z0-9_.:-]{1,40}",
        prop::array::uniform32(1_u8..=255_u8),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
    )
        .prop_map(
            |(reason, actor, preserve_replay, preserve_ckpts, replicate)| {
                InstancePersistencePolicy::PinnedPermanent {
                    pin_reason: reason,
                    pinned_by: actor,
                    preserve_full_replay: preserve_replay,
                    preserve_all_checkpoints: preserve_ckpts,
                    replicate_to_hosted: replicate,
                }
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn pass4_ownership_invariant_and_lease_domain_contract(
        policy in prop_oneof![
            Just(InstancePersistencePolicy::default_ephemeral()),
            autosaved_policy_strategy(),
            pinned_policy_strategy(),
        ],
    ) {
        prop_assert!(assert_policy_ownership_invariant(&policy).is_ok());
        let scope = policy_durability_ownership_scope(&policy);
        match &policy {
            InstancePersistencePolicy::Ephemeral { .. } => {
                prop_assert_eq!(scope, OwnershipScope::WorldSession);
                prop_assert!(scope.require_lease_domain().is_ok());
            }
            InstancePersistencePolicy::AutoSaved { .. }
            | InstancePersistencePolicy::PinnedPermanent { .. } => {
                prop_assert_eq!(scope, OwnershipScope::LocalOwner);
                prop_assert_eq!(
                    scope.require_lease_domain(),
                    Err(LeasePolicyError::LocalOwnershipCannotExpire {
                        scope: OwnershipScope::LocalOwner,
                    })
                );
                prop_assert!(policy.require_durability_lease_domain().is_err());
            }
        }
    }

    #[test]
    fn pool_class_conversion_floors_subsecond_intervals_and_saturates_overflow(
        autosave_interval_ms in prop_oneof![0_u64..=2_500, any::<u64>()],
        checkpoint_interval_secs in prop_oneof![
            0_u64..=10,
            (u64::MAX / 1_000)..=u64::MAX,
            any::<u64>(),
        ],
        instance_id in "[a-z0-9_-]{1,32}",
    ) {
        let policy = InstancePersistencePolicy::AutoSaved {
            autosave_every_ticks: 30,
            autosave_interval_ms,
            keep_latest_checkpoints: 5,
            keep_replay: true,
            backup_to_hosted: true,
            retention_grace_ms: 60_000,
        };
        let pool_class = policy_to_pool_class(&policy, &instance_id);
        match pool_class {
            InstancePersistenceClass::AutoSaved { checkpoint_interval_secs: secs } => {
                prop_assert_eq!(secs, (autosave_interval_ms / 1_000).max(1));
                prop_assert!(secs >= 1);
            }
            other => prop_assert!(false, "expected AutoSaved pool class, got {other:?}"),
        }

        let default_policy = pool_class_to_default_policy(
            &InstancePersistenceClass::AutoSaved { checkpoint_interval_secs },
            [0_u8; 32],
        );
        match default_policy {
            InstancePersistencePolicy::AutoSaved { autosave_interval_ms: ms, .. } => {
                prop_assert_eq!(ms, checkpoint_interval_secs.max(1).saturating_mul(1_000));
                prop_assert!(ms >= 1_000);
            }
            other => prop_assert!(false, "expected AutoSaved policy, got {other:?}"),
        }
    }

    #[test]
    fn pinned_pool_class_applies_zero_actor_and_blank_reason_fallbacks(
        blank in "[ \t\r\n]{0,8}",
        non_blank in "[a-zA-Z0-9_:-]{1,32}",
        nonzero_actor in prop::array::uniform32(1_u8..=255_u8),
        instance_id in "[a-z0-9_-]{1,24}",
    ) {
        let blank_class = InstancePersistenceClass::PinnedPermanent {
            gc_pin_id: blank,
            lease_id: None,
        };
        let fallback = pool_class_to_default_policy(&blank_class, [0_u8; 32]);
        match fallback {
            InstancePersistencePolicy::PinnedPermanent { pin_reason, pinned_by, .. } => {
                prop_assert_eq!(pin_reason, "pool-pinned-permanent");
                prop_assert_eq!(pinned_by, [1_u8; 32]);
            }
            other => prop_assert!(false, "expected PinnedPermanent, got {other:?}"),
        }

        let named_class = InstancePersistenceClass::PinnedPermanent {
            gc_pin_id: non_blank.clone(),
            lease_id: None,
        };
        let preserved = pool_class_to_default_policy(&named_class, nonzero_actor);
        // Convert back before the match below consumes `preserved`
        // (`InstancePersistencePolicy` is not `Copy`).
        let back = policy_to_pool_class(&preserved, &instance_id);
        match preserved {
            InstancePersistencePolicy::PinnedPermanent { pin_reason, pinned_by, .. } => {
                prop_assert_eq!(pin_reason, non_blank);
                prop_assert_eq!(pinned_by, nonzero_actor);
            }
            other => prop_assert!(false, "expected PinnedPermanent, got {other:?}"),
        }

        prop_assert_eq!(
            back,
            InstancePersistenceClass::PinnedPermanent {
                gc_pin_id: format!("permanent:{instance_id}"),
                lease_id: None,
            }
        );
    }

    #[test]
    fn autosave_scheduler_isolates_instances_and_rejects_stale_epochs_without_mutating(
        id_a in "a-[a-z0-9]{1,12}",
        id_b in "b-[a-z0-9]{1,12}",
        e1 in 2_u64..=10_000_000,
        bump in 1_u64..=10_000_000,
        tick in any::<u64>(),
        now_ms in any::<u64>(),
    ) {
        let mut sched = AutoSaveScheduler::new();

        // Unseen instances are initially due across all policies.
        prop_assert!(sched.is_due(&id_a, &InstancePersistencePolicy::default_ephemeral(), tick, now_ms));
        prop_assert!(sched.is_due(&id_a, &InstancePersistencePolicy::default_autosaved(), tick, now_ms));

        // Zero epoch is always rejected with presented=0, active=1.
        match sched.set_write_lease_epoch(&id_a, 0) {
            Err(WorldPersistenceError::Contract(GamePersistenceError::StaleWriteEpoch {
                presented,
                active,
            })) => {
                prop_assert_eq!(presented, 0);
                prop_assert_eq!(active, 1);
            }
            other => prop_assert!(false, "expected StaleWriteEpoch(0, 1), got {other:?}"),
        }

        let e2 = e1.saturating_add(bump);
        prop_assert!(sched.set_write_lease_epoch(&id_a, e1).is_ok());
        prop_assert!(sched.set_write_lease_epoch(&id_a, e2).is_ok());
        // Idempotent replay of current epoch succeeds.
        prop_assert!(sched.set_write_lease_epoch(&id_a, e2).is_ok());

        // Stale epoch on id_a fails with exact (presented, active) and does not regress state.
        let stale = e2.saturating_sub(1);
        match sched.set_write_lease_epoch(&id_a, stale) {
            Err(WorldPersistenceError::Contract(GamePersistenceError::StaleWriteEpoch {
                presented,
                active,
            })) => {
                prop_assert_eq!(presented, stale);
                prop_assert_eq!(active, e2);
            }
            other => prop_assert!(false, "expected StaleWriteEpoch({stale}, {e2}), got {other:?}"),
        }
        // Advancing id_a does not constrain independent instance id_b.
        prop_assert!(sched.set_write_lease_epoch(&id_b, 1).is_ok());
    }

    #[test]
    fn hosted_backup_url_validation_and_client_builder_fail_closed(
        host in r"[a-z]{2,10}\.[a-z]{2,5}",
        seg in "[a-z0-9_-]{1,12}",
        port in 1024_u16..=65535_u16,
        slashes in 0_usize..=4,
        max_bytes in any::<u64>(),
        loopback in prop_oneof![
            Just("localhost"),
            Just("LOCALHOST"),
            Just("127.0.0.1"),
            Just("[::1]"),
        ],
        bad_scheme in prop_oneof![Just("ftp"), Just("file"), Just("ws"), Just("wss")],
    ) {
        let trailing = "/".repeat(slashes);
        let https_raw = format!("  https://{host}:{port}/{seg}{trailing}  ");
        let normalized = validate_hosted_backup_url(&https_raw);
        prop_assert!(normalized.is_ok());
        if let Ok(url) = normalized {
            prop_assert!(!url.ends_with('/'));
            prop_assert!(!url.starts_with(' '));
            let client = HostedBackupSyncClient::new(&https_raw, Some("tok".to_owned()));
            prop_assert!(client.is_ok());
            if let Ok(c) = client {
                let c = c.with_max_archive_bytes(max_bytes);
                prop_assert_eq!(c.base_url(), url.as_str());
            }
        }

        // Loopback http:// is allowed (including uppercase LOCALHOST).
        let lb_url = format!("http://{loopback}:{port}/{seg}");
        prop_assert!(validate_hosted_backup_url(&lb_url).is_ok());

        // Non-loopback cleartext http://, non-HTTP(S) schemes, backslashes, control chars,
        // userinfo, queries, and fragments are all rejected fail-closed.
        // Bind each URL first: `prop_assert!` stringifies its condition
        // into a format string, so captured identifiers inside a nested
        // `format!` do not resolve.
        let cleartext = format!("http://{host}:{port}/{seg}");
        let bad_scheme_url = format!("{bad_scheme}://{host}/{seg}");
        let backslash_url = format!("https://{host}\\{seg}");
        let control_url = format!("https://{host}/{seg}\x07");
        let userinfo_url = format!("https://u:p@{host}/{seg}");
        let query_url = format!("https://{host}/{seg}?a=1");
        let fragment_url = format!("https://{host}/{seg}#frag");
        prop_assert!(validate_hosted_backup_url(&cleartext).is_err());
        prop_assert!(validate_hosted_backup_url(&bad_scheme_url).is_err());
        prop_assert!(validate_hosted_backup_url(&backslash_url).is_err());
        prop_assert!(validate_hosted_backup_url(&control_url).is_err());
        prop_assert!(validate_hosted_backup_url(&userinfo_url).is_err());
        prop_assert!(validate_hosted_backup_url(&query_url).is_err());
        prop_assert!(validate_hosted_backup_url(&fragment_url).is_err());
    }

    #[test]
    fn hosted_backup_push_receipt_json_roundtrip_and_deny_unknown_fields(
        backup_id in "[A-Za-z0-9_-]{1,32}",
        manifest_digest in "[0-9a-f]{64}",
        archive_blake3 in "[0-9a-f]{64}",
        archive_bytes in any::<u64>(),
        extra_key in "[a-z]{3,12}",
    ) {
        let receipt = HostedBackupPushReceipt {
            backup_id,
            manifest_digest,
            archive_blake3,
            archive_bytes,
            custody: None,
        };
        let encoded = serde_json::to_string(&receipt);
        prop_assert!(encoded.is_ok());
        if let Ok(json_str) = encoded {
            let decoded: Result<HostedBackupPushReceipt, _> = serde_json::from_str(&json_str);
            prop_assert_eq!(decoded.ok(), Some(receipt.clone()));
        }

        let mut val = serde_json::to_value(&receipt).ok();
        let known = matches!(
            extra_key.as_str(),
            "backup_id" | "manifest_digest" | "archive_blake3" | "archive_bytes" | "custody"
        );
        if !known {
            if let Some(serde_json::Value::Object(ref mut map)) = val {
                map.insert(extra_key, serde_json::Value::Bool(true));
            }
            if let Some(v) = val {
                prop_assert!(serde_json::from_value::<HostedBackupPushReceipt>(v).is_err());
            }
        }
    }
}
