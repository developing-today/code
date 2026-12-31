//! Property-based and boundary audit tests for [`id_worlds::instance_persistence`].
//!
//! Covers:
//! - Pass 4 [`OwnershipScope`] / [`InstancePersistenceClass`] conversions,
//!   clamping, saturating multiplication at `u64::MAX`, and zero-actor /
//!   blank-reason fallbacks;
//! - [`AutoSaveScheduler`] monotonic `WriteEpoch` fencing, zero-epoch
//!   rejection, and cross-instance isolation;
//! - [`validate_hosted_backup_url`] and [`HostedBackupSyncClient::new`]
//!   fail-closed TLS, loopback allowlist, trailing-slash normalization, and
//!   invalid-character rejection;
//! - [`HostedBackupPushReceipt`] JSON round-trip and `deny_unknown_fields`
//!   rejection.

use id_caps::lease_policy::{LeasePolicyError, OwnershipScope};
use id_core::game_persistence::{GamePersistenceError, InstancePersistencePolicy};
use id_worlds::instance_persistence::{
    AutoSaveScheduler, HostedBackupPushReceipt, HostedBackupSyncClient, WorldPersistenceError,
    assert_policy_ownership_invariant, policy_durability_ownership_scope, policy_to_pool_class,
    pool_class_to_default_policy, validate_hosted_backup_url,
};
use id_worlds::instance_pool::InstancePersistenceClass;
use proptest::prelude::*;

fn arb_instance_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,20}"
}

fn arb_hex64() -> impl Strategy<Value = String> {
    "[0-9a-f]{64}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_policy_and_pool_class_ownership_and_clamping_invariants(
        instance_id in arb_instance_id(),
        interval_ms in prop_oneof![
            Just(0_u64),
            1_u64..=999_u64,
            1_000_u64..=3_600_000_u64,
            Just(u64::MAX),
        ],
        interval_secs in prop_oneof![
            Just(0_u64),
            1_u64..=86_400_u64,
            Just(u64::MAX),
        ],
        actor in any::<[u8; 32]>(),
        reason in "[a-z0-9_-]{1,24}",
    ) {
        // Ephemeral policy binds to lease-governed WorldSession scope.
        let ephemeral = InstancePersistencePolicy::default_ephemeral();
        prop_assert_eq!(
            policy_durability_ownership_scope(&ephemeral),
            OwnershipScope::WorldSession
        );
        prop_assert!(assert_policy_ownership_invariant(&ephemeral).is_ok());
        prop_assert_eq!(
            policy_to_pool_class(&ephemeral, &instance_id),
            InstancePersistenceClass::Ephemeral
        );

        // AutoSaved policy binds to non-expiring LocalOwner scope and clamps to >= 1s.
        let autosaved = InstancePersistencePolicy::AutoSaved {
            autosave_every_ticks: 30,
            autosave_interval_ms: interval_ms,
            keep_latest_checkpoints: 5,
            keep_replay: true,
            backup_to_hosted: true,
            retention_grace_ms: 60_000,
        };
        let autosaved_scope = policy_durability_ownership_scope(&autosaved);
        prop_assert_eq!(autosaved_scope, OwnershipScope::LocalOwner);
        prop_assert_eq!(
            autosaved_scope.require_lease_domain(),
            Err(LeasePolicyError::LocalOwnershipCannotExpire {
                scope: OwnershipScope::LocalOwner,
            })
        );
        prop_assert!(assert_policy_ownership_invariant(&autosaved).is_ok());

        let pool_autosaved = policy_to_pool_class(&autosaved, &instance_id);
        prop_assert_eq!(
            pool_autosaved,
            InstancePersistenceClass::AutoSaved {
                checkpoint_interval_secs: (interval_ms / 1_000).max(1),
            }
        );

        let rebuilt_autosaved = pool_class_to_default_policy(
            &InstancePersistenceClass::AutoSaved {
                checkpoint_interval_secs: interval_secs,
            },
            actor,
        );
        prop_assert!(assert_policy_ownership_invariant(&rebuilt_autosaved).is_ok());
        if let InstancePersistencePolicy::AutoSaved {
            autosave_interval_ms,
            ..
        } = rebuilt_autosaved
        {
            prop_assert_eq!(
                autosave_interval_ms,
                interval_secs.max(1).saturating_mul(1_000)
            );
        } else {
            prop_assert!(false, "expected AutoSaved policy from AutoSaved pool class");
        }

        // PinnedPermanent policy preserves non-expiring LocalOwner and non-zero actor.
        let pinned = InstancePersistencePolicy::PinnedPermanent {
            pin_reason: reason.clone(),
            pinned_by: if actor == [0_u8; 32] { [2_u8; 32] } else { actor },
            preserve_full_replay: true,
            preserve_all_checkpoints: true,
            replicate_to_hosted: true,
        };
        prop_assert_eq!(
            policy_durability_ownership_scope(&pinned),
            OwnershipScope::LocalOwner
        );
        prop_assert!(assert_policy_ownership_invariant(&pinned).is_ok());
        let pool_pinned = policy_to_pool_class(&pinned, &instance_id);
        prop_assert_eq!(
            pool_pinned.clone(),
            InstancePersistenceClass::PinnedPermanent {
                gc_pin_id: format!("permanent:{instance_id}"),
                lease_id: None,
            }
        );

        let rebuilt_pinned = pool_class_to_default_policy(&pool_pinned, actor);
        prop_assert!(assert_policy_ownership_invariant(&rebuilt_pinned).is_ok());
        if let InstancePersistencePolicy::PinnedPermanent {
            pin_reason,
            pinned_by,
            ..
        } = rebuilt_pinned
        {
            prop_assert_eq!(pin_reason, format!("permanent:{instance_id}"));
            let expected_actor = if actor == [0_u8; 32] {
                [1_u8; 32]
            } else {
                actor
            };
            prop_assert_eq!(pinned_by, expected_actor);
        } else {
            prop_assert!(false, "expected PinnedPermanent policy from PinnedPermanent pool class");
        }
    }

    #[test]
    fn prop_autosave_scheduler_epoch_fencing_and_cross_instance_isolation(
        suffix_a in "[a-z0-9]{1,12}",
        suffix_b in "[a-z0-9]{1,12}",
        e1 in 1_u64..=100_000_u64,
        delta1 in 0_u64..=100_000_u64,
        delta2 in 1_u64..=100_000_u64,
        epoch_b in 1_u64..=100_000_u64,
        tick in any::<u64>(),
        now_ms in any::<u64>(),
    ) {
        let inst_a = format!("inst-a-{suffix_a}");
        let inst_b = format!("inst-b-{suffix_b}");
        let mut scheduler = AutoSaveScheduler::new();

        // Zero epoch always fails closed with StaleWriteEpoch { presented: 0, active: 1 }.
        match scheduler.set_write_lease_epoch(&inst_a, 0) {
            Err(WorldPersistenceError::Contract(GamePersistenceError::StaleWriteEpoch {
                presented: 0,
                active: 1,
            })) => {}
            other => {
                prop_assert!(false, "expected StaleWriteEpoch(0, 1), got {other:?}");
            }
        }

        // Unsaved instances are always due regardless of policy/tick/time.
        prop_assert!(scheduler.is_due(
            &inst_a,
            &InstancePersistencePolicy::default_autosaved(),
            tick,
            now_ms,
        ));

        let e2 = e1.saturating_add(delta1);
        let e3 = e2.saturating_add(delta2);
        prop_assert!(scheduler.set_write_lease_epoch(&inst_a, e1).is_ok());
        prop_assert!(scheduler.set_write_lease_epoch(&inst_a, e2).is_ok());
        prop_assert!(scheduler.set_write_lease_epoch(&inst_a, e3).is_ok());

        // Regression below active epoch fails closed with exact active watermark.
        let stale = e3.saturating_sub(1);
        match scheduler.set_write_lease_epoch(&inst_a, stale) {
            Err(WorldPersistenceError::Contract(GamePersistenceError::StaleWriteEpoch {
                presented,
                active,
            })) => {
                prop_assert_eq!(presented, stale);
                prop_assert_eq!(active, e3);
            }
            other => {
                prop_assert!(false, "expected StaleWriteEpoch({stale}, {e3}), got {other:?}");
            }
        }

        // Distinct instance B remains completely isolated from instance A's epoch watermark.
        prop_assert!(scheduler.set_write_lease_epoch(&inst_b, epoch_b).is_ok());
        prop_assert!(scheduler.is_due(
            &inst_b,
            &InstancePersistencePolicy::default_autosaved(),
            tick,
            now_ms,
        ));
    }

    #[test]
    fn prop_validate_hosted_backup_url_normalizes_and_rejects_invalid_inputs(
        host in "[a-z][a-z0-9]{1,10}\\.[a-z]{2,6}",
        seg in "[a-z0-9_-]{1,12}",
        port in 1024_u16..=65535_u16,
        loopback in prop_oneof![
            Just("localhost"),
            Just("LOCALHOST"),
            Just("127.0.0.1"),
            Just("[::1]"),
        ],
        bad_scheme in prop_oneof![Just("ftp"), Just("ws"), Just("wss"), Just("file")],
    ) {
        let https_raw = format!("  https://{host}:{port}/{seg}///  ");
        let normalized = validate_hosted_backup_url(&https_raw);
        prop_assert!(normalized.is_ok());
        if let Ok(url) = normalized {
            prop_assert_eq!(&url, &format!("https://{host}:{port}/{seg}"));
            prop_assert!(!url.ends_with('/'));
            let client = HostedBackupSyncClient::new(&https_raw, None);
            prop_assert!(client.is_ok());
            if let Ok(c) = client {
                prop_assert_eq!(c.base_url(), url.as_str());
            }
        }

        let loopback_raw = format!("http://{loopback}:{port}/{seg}/");
        prop_assert!(validate_hosted_backup_url(&loopback_raw).is_ok());

        // Fail-closed rejections: non-loopback cleartext, credentials, query, fragment, backslash, scheme.
        let rejected_cases = [
            format!("http://{host}:{port}/{seg}"),
            format!("https://alice:secret@{host}/{seg}"),
            format!("https://{host}/{seg}?store=1"),
            format!("https://{host}/{seg}#frag"),
            format!("https://{host}\\{seg}"),
            format!("{bad_scheme}://{host}/{seg}"),
            format!("https://{host}/\x07{seg}"),
        ];
        for bad in &rejected_cases {
            match validate_hosted_backup_url(bad) {
                Err(WorldPersistenceError::InvalidHostedUrl { .. }) => {}
                other => {
                    prop_assert!(
                        false,
                        "expected InvalidHostedUrl for `{bad}`, got {other:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn prop_hosted_backup_push_receipt_json_roundtrip_and_unknown_field_rejection(
        backup_id in "[A-Za-z0-9_-]{1,24}",
        manifest_digest in arb_hex64(),
        archive_blake3 in arb_hex64(),
        archive_bytes in any::<u64>(),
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
            let decoded = serde_json::from_str::<HostedBackupPushReceipt>(&json_str);
            prop_assert!(decoded.is_ok());
            if let Ok(parsed) = decoded {
                prop_assert_eq!(parsed, receipt);
            }

            // Inject an unknown field and verify #[serde(deny_unknown_fields)] rejects it.
            let tampered = format!(
                "{},\"extra_field\":true}}",
                json_str.trim_end_matches('}')
            );
            prop_assert!(serde_json::from_str::<HostedBackupPushReceipt>(&tampered).is_err());
        }
    }
}

#[test]
fn validate_hosted_backup_url_boundary_cases() {
    for empty_or_malformed in ["", "   ", "https://", "http://", "http://127.0.0.2:8080"] {
        assert!(
            matches!(
                validate_hosted_backup_url(empty_or_malformed),
                Err(WorldPersistenceError::InvalidHostedUrl { .. })
            ),
            "expected InvalidHostedUrl for `{empty_or_malformed}`"
        );
    }

    let ok = validate_hosted_backup_url("https://backup.example.com///");
    assert!(ok.is_ok());
    if let Ok(normalized) = ok {
        assert_eq!(normalized, "https://backup.example.com");
    }

    let client = HostedBackupSyncClient::new("https://backup.example.com/", None);
    assert!(client.is_ok());
    if let Ok(c) = client {
        let bounded = c.with_max_archive_bytes(0);
        assert_eq!(bounded.base_url(), "https://backup.example.com");
    }
}

#[test]
fn pool_class_extreme_saturation_and_pinned_fallbacks() {
    let min_auto = pool_class_to_default_policy(
        &InstancePersistenceClass::AutoSaved {
            checkpoint_interval_secs: 0,
        },
        [0_u8; 32],
    );
    assert!(matches!(
        min_auto,
        InstancePersistencePolicy::AutoSaved {
            autosave_interval_ms: 1_000,
            ..
        }
    ));

    let max_auto = pool_class_to_default_policy(
        &InstancePersistenceClass::AutoSaved {
            checkpoint_interval_secs: u64::MAX,
        },
        [0_u8; 32],
    );
    assert!(matches!(
        max_auto,
        InstancePersistencePolicy::AutoSaved {
            autosave_interval_ms: u64::MAX,
            ..
        }
    ));

    let pinned_fallback = pool_class_to_default_policy(
        &InstancePersistenceClass::PinnedPermanent {
            gc_pin_id: "   \t\n  ".to_owned(),
            lease_id: None,
        },
        [0_u8; 32],
    );
    assert!(matches!(
        pinned_fallback,
        InstancePersistencePolicy::PinnedPermanent {
            ref pin_reason,
            pinned_by,
            ..
        } if pin_reason == "pool-pinned-permanent" && pinned_by == [1_u8; 32]
    ));
}
