//! Cross-module property-based tests for `instance_persistence` and
//! `instance_pool`.
//!
//! Refs #20785.

use std::collections::BTreeSet;
use std::str::FromStr;

use id_caps::lease_policy::OwnershipScope;
use id_core::game_persistence::InstancePersistencePolicy;
use id_worlds::instance_persistence::{
    assert_policy_ownership_invariant, policy_durability_ownership_scope, policy_to_pool_class,
    pool_class_to_default_policy, validate_hosted_backup_url,
};
use id_worlds::instance_pool::{
    GameInstanceDescriptor, GraduationError, GraduationSnapshot, HostingShape,
    InstancePersistenceClass, verify_graduation_invariants,
};
use proptest::prelude::*;

fn shape_strategy() -> impl Strategy<Value = HostingShape> {
    prop_oneof![
        Just(HostingShape::SoloLan),
        Just(HostingShape::FriendTicket),
        Just(HostingShape::CommunityHub),
        Just(HostingShape::HostedBackstop),
    ]
}

fn slug_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,18}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_policy_ownership_invariant_and_pool_class_roundtrip(
        instance_id in slug_strategy(),
        interval_secs in 1_u64..3_600,
        pinned_by in any::<[u8; 32]>(),
    ) {
        let classes = [
            InstancePersistenceClass::Ephemeral,
            InstancePersistenceClass::AutoSaved {
                checkpoint_interval_secs: interval_secs,
            },
            InstancePersistenceClass::PinnedPermanent {
                gc_pin_id: format!("permanent:{instance_id}"),
                lease_id: None,
            },
        ];

        for class in &classes {
            let policy = pool_class_to_default_policy(class, pinned_by);
            assert_policy_ownership_invariant(&policy)
                .map_err(|err| TestCaseError::fail(format!("ownership invariant failed: {err}")))?;

            let scope = policy_durability_ownership_scope(&policy);
            match &policy {
                InstancePersistencePolicy::Ephemeral { .. } => {
                    prop_assert_eq!(scope, OwnershipScope::WorldSession);
                }
                InstancePersistencePolicy::AutoSaved { .. }
                | InstancePersistencePolicy::PinnedPermanent { .. } => {
                    prop_assert_eq!(scope, OwnershipScope::LocalOwner);
                }
            }

            let roundtrip = policy_to_pool_class(&policy, &instance_id);
            prop_assert_eq!(roundtrip.kind_str(), class.kind_str());
            prop_assert_eq!(roundtrip.is_pinned_permanent(), class.is_pinned_permanent());
        }
    }

    #[test]
    fn prop_hosting_shape_string_roundtrip_and_obligations_monotonicity(
        shape_a in shape_strategy(),
        shape_b in shape_strategy(),
        world_id in slug_strategy(),
        other_world_id in slug_strategy(),
        caps in prop::collection::btree_set("[a-z]{2,10}", 0..6),
    ) {
        let parsed = HostingShape::from_str(shape_a.as_str())
            .map_err(|err| TestCaseError::fail(format!("HostingShape FromStr failed: {err}")))?;
        prop_assert_eq!(parsed, shape_a);

        let ob = shape_a.obligations();
        prop_assert!(ob.preserves_world_id_on_graduation);
        prop_assert!(ob.allows_custom_encrypted_relay);
        if ob.requires_central_hosted_custody {
            prop_assert!(ob.supports_multi_instance_pool);
            prop_assert!(ob.requires_endpoint_ticket);
        }

        let before = GraduationSnapshot {
            world_id: world_id.clone(),
            journal_schema: "id.journal/v1".to_owned(),
            capabilities: caps.clone(),
            shape: shape_a,
        };
        let after_ok = GraduationSnapshot {
            shape: shape_b,
            ..before.clone()
        };
        prop_assert_eq!(verify_graduation_invariants(&before, &after_ok), Ok(()));

        if world_id != other_world_id {
            let after_bad_id = GraduationSnapshot {
                world_id: other_world_id,
                ..after_ok.clone()
            };
            prop_assert!(matches!(
                verify_graduation_invariants(&before, &after_bad_id),
                Err(GraduationError::WorldIdChanged { .. })
            ), "assertion failed");
        }

        let mut widened_caps: BTreeSet<String> = caps;
        widened_caps.insert("extra-cap".to_owned());
        let after_bad_caps = GraduationSnapshot {
            capabilities: widened_caps,
            ..after_ok
        };
        prop_assert_eq!(
            verify_graduation_invariants(&before, &after_bad_caps),
            Err(GraduationError::CapabilitiesChanged)
        );
    }

    #[test]
    fn prop_game_instance_utilization_and_idle_drain_bounds(
        active_players in 0_u32..50,
        max_players in 0_u32..50,
        active_spectators in 0_u32..10,
        last_activity_ms in 0_u64..100_000,
        elapsed_ms in 0_u64..100_000,
        idle_after_ms in 1_u64..50_000,
    ) {
        let desc = GameInstanceDescriptor {
            instance_id: "inst-1".to_owned(),
            world_id: "world-1".to_owned(),
            app_id: "app-1".to_owned(),
            title: "Audit Game".to_owned(),
            host_node: "node-1".to_owned(),
            hosting_shape: HostingShape::CommunityHub,
            persistence: InstancePersistenceClass::Ephemeral,
            active_players,
            max_players,
            active_spectators,
            last_sequence: 1,
            graph_head: [0_u8; 32],
            last_activity_ms,
            replica_host: None,
            replica_verified_through_sequence: None,
            draining: false,
        };

        let util = desc.utilization_permille();
        if max_players == 0 {
            prop_assert_eq!(util, 1000);
        } else if active_players == 0 {
            prop_assert_eq!(util, 0);
        } else if active_players == max_players {
            prop_assert_eq!(util, 1000);
        }

        let now_ms = last_activity_ms.saturating_add(elapsed_ms);
        let expected_idle = active_players == 0
            && active_spectators == 0
            && elapsed_ms >= idle_after_ms;
        prop_assert_eq!(desc.is_idle_for_drain(now_ms, idle_after_ms), expected_idle);
    }

    #[test]
    fn prop_hosted_backup_url_validation_fail_closed(
        host in "[a-z]{3,10}",
        port in 1024_u16..65_000,
        path_seg in "[a-z0-9-]{1,12}",
    ) {
        let valid_https = format!("https://{host}.example.com/{path_seg}/");
        let normalized = validate_hosted_backup_url(&valid_https)
            .map_err(|err| TestCaseError::fail(format!("valid https rejected: {err}")))?;
        prop_assert!(!normalized.ends_with('/'));

        let valid_loopback = format!("http://127.0.0.1:{port}/{path_seg}");
        prop_assert!(validate_hosted_backup_url(&valid_loopback).is_ok());

        // Credentials, query, fragment, backslash, and non-HTTP schemes must fail closed.
        prop_assert!(validate_hosted_backup_url(&format!("https://user:pass@{}.example.com", host)).is_err(), "assertion failed");
        prop_assert!(validate_hosted_backup_url(&format!("https://{}.example.com?token=1", host)).is_err(), "assertion failed");
        prop_assert!(validate_hosted_backup_url(&format!("https://{}.example.com#frag", host)).is_err(), "assertion failed");
        prop_assert!(validate_hosted_backup_url(&format!("ftp://{}.example.com", host)).is_err(), "assertion failed");
        prop_assert!(validate_hosted_backup_url(&format!("https://{}.example.com\\bad", host)).is_err(), "assertion failed");
    }
}
