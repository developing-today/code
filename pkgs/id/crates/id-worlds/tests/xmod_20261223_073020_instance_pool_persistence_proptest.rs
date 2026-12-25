//! Cross-module property-based tests for `instance_persistence` and
//! `instance_pool` (run 20261223-073020, Refs #20785).

use std::collections::BTreeSet;
use std::str::FromStr;

use id_worlds::instance_persistence::{
    assert_policy_ownership_invariant, policy_durability_ownership_scope, policy_to_pool_class,
    pool_class_to_default_policy, validate_hosted_backup_url,
};
use id_worlds::instance_pool::{
    GraduationError, GraduationSnapshot, HostingShape, InstancePersistenceClass,
    InstancePoolConfig, InstancePoolOrchestrator, LanGameRegistration, PoolError,
    verify_graduation_invariants,
};
use proptest::prelude::*;

fn arb_hosting_shape() -> impl Strategy<Value = HostingShape> {
    prop_oneof![
        Just(HostingShape::SoloLan),
        Just(HostingShape::FriendTicket),
        Just(HostingShape::CommunityHub),
        Just(HostingShape::HostedBackstop),
    ]
}

fn arb_persistence_class() -> impl Strategy<Value = InstancePersistenceClass> {
    prop_oneof![
        Just(InstancePersistenceClass::Ephemeral),
        (0u64..=86_400u64).prop_map(|checkpoint_interval_secs| {
            InstancePersistenceClass::AutoSaved {
                checkpoint_interval_secs,
            }
        }),
        "[a-z0-9_-]{3,16}".prop_map(|gc_pin_id| InstancePersistenceClass::PinnedPermanent {
            gc_pin_id,
            lease_id: None,
        }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_instance_persistence_policy_class_roundtrip_and_ownership_invariant(
        class in arb_persistence_class(),
        pinned_by in any::<[u8; 32]>(),
        instance_id in "[a-z0-9_-]{3,16}",
    ) {
        let policy = pool_class_to_default_policy(&class, pinned_by);
        prop_assert!(assert_policy_ownership_invariant(&policy).is_ok());

        let scope = policy_durability_ownership_scope(&policy);
        let roundtripped = policy_to_pool_class(&policy, &instance_id);
        prop_assert_eq!(roundtripped.kind_str(), class.kind_str());
        prop_assert_eq!(roundtripped.is_pinned_permanent(), class.is_pinned_permanent());

        if matches!(class, InstancePersistenceClass::Ephemeral) {
            prop_assert!(scope.require_lease_domain().is_ok());
        } else {
            prop_assert!(scope.require_lease_domain().is_err());
        }
    }

    #[test]
    fn prop_hosted_backup_url_rejects_credentials_queries_fragments_and_non_https(
        host in "[a-z]{3,12}",
        path in "[a-z0-9/_-]{0,20}",
        query in "[a-z0-9=]{1,12}",
    ) {
        let valid = format!("https://{host}.example/{path}");
        prop_assert!(validate_hosted_backup_url(&valid).is_ok());

        let with_query = format!("https://{host}.example/{path}?{query}");
        prop_assert!(validate_hosted_backup_url(&with_query).is_err());

        let with_fragment = format!("https://{host}.example/{path}#frag");
        prop_assert!(validate_hosted_backup_url(&with_fragment).is_err());

        let with_creds = format!("https://user:pass@{host}.example/{path}");
        prop_assert!(validate_hosted_backup_url(&with_creds).is_err());

        let plain_http = format!("http://{host}.example/{path}");
        prop_assert!(validate_hosted_backup_url(&plain_http).is_err());
    }

    #[test]
    fn prop_hosting_shape_graduation_and_pool_saturation_invariants(
        shape_before in arb_hosting_shape(),
        shape_after in arb_hosting_shape(),
        world_id in "[a-z0-9_-]{3,16}",
        other_world_id in "[a-z0-9_-]{3,16}",
        caps in prop::collection::btree_set("[a-z.]{3,16}", 0..=5),
        max_local in 1usize..=4,
    ) {
        // HostingShape wire spelling round-trips via FromStr.
        prop_assert_eq!(HostingShape::from_str(shape_before.as_str()), Ok(shape_before));

        let before = GraduationSnapshot {
            world_id: world_id.clone(),
            journal_schema: "id.journal/v1".to_owned(),
            capabilities: caps.clone(),
            shape: shape_before,
        };
        let after_same = GraduationSnapshot {
            world_id: world_id.clone(),
            journal_schema: "id.journal/v1".to_owned(),
            capabilities: caps,
            shape: shape_after,
        };
        prop_assert_eq!(verify_graduation_invariants(&before, &after_same), Ok(()));

        if other_world_id != world_id {
            let mut mutated = after_same;
            mutated.world_id = other_world_id;
            prop_assert!(matches!(
                verify_graduation_invariants(&before, &mutated),
                Err(GraduationError::WorldIdChanged { .. })
            ), "assertion failed");
        }

        // Pool orchestrator enforces max_local_instances_per_app and protects PinnedPermanent from idle drain.
        let mut cfg = InstancePoolConfig::default();
        cfg.max_local_instances_per_app = max_local;
        let mut pool = InstancePoolOrchestrator::new("node-a", cfg);
        pool.register_game(LanGameRegistration {
            app_id: "chess".to_owned(),
            title: "Chess".to_owned(),
            max_players: 2,
            supports_spectators: true,
            default_persistence: InstancePersistenceClass::PinnedPermanent {
                gc_pin_id: "pin-chess".to_owned(),
                lease_id: None,
            },
            requires_cross_world_write: false,
        });

        for i in 0..max_local {
            let spawned = pool.spawn_local_instance("chess", None, shape_before, None, 1_000 + i as u64);
            prop_assert!(spawned.is_ok());
        }
        let overflow = pool.spawn_local_instance("chess", None, shape_before, None, 2_000);
        prop_assert!(matches!(overflow, Err(PoolError::PoolSaturated { .. })), "assertion failed");

        // PinnedPermanent instances must never be evicted by idle drain.
        let drained = pool.drain_idle(u64::MAX / 2);
        prop_assert!(drained.is_empty());
        prop_assert_eq!(pool.instances_for_app("chess").len(), max_local);
    }
}
