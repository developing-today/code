//! Property-based tests for `instance_pool` hosting-shape/graduation/descriptor
//! invariants and `instance_persistence` Pass 4 ownership-scope bridges.

use std::collections::BTreeSet;
use std::str::FromStr;

use id_caps::lease_policy::OwnershipScope;
use id_core::game_persistence::InstancePersistencePolicy;
use id_worlds::instance_persistence::{
    assert_policy_ownership_invariant, policy_durability_ownership_scope, policy_to_pool_class,
    pool_class_to_default_policy,
};
use id_worlds::instance_pool::{
    GameInstanceDescriptor, GraduationError, GraduationSnapshot, HostingShape,
    InstancePersistenceClass, InstancePoolConfig, InstancePoolOrchestrator,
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
        (0_u64..86_400_u64).prop_map(|checkpoint_interval_secs| {
            InstancePersistenceClass::AutoSaved {
                checkpoint_interval_secs,
            }
        }),
        (
            "[a-z0-9 _-]{0,24}",
            proptest::option::of("[a-z0-9_-]{1,16}")
        )
            .prop_map(
                |(gc_pin_id, lease_id)| InstancePersistenceClass::PinnedPermanent {
                    gc_pin_id,
                    lease_id,
                }
            ),
    ]
}

fn arb_caps() -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::btree_set("[a-z0-9._-]{1,16}", 0..8)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_hosting_shape_parse_serde_and_obligations(
        shape in arb_hosting_shape(),
        bad_raw in "[0-9]{1,12}",
    ) {
        let wire = shape.as_str();
        let parsed = HostingShape::from_str(wire)
            .map_err(|e| TestCaseError::fail(format!("FromStr failed for {wire}: {e}")))?;
        prop_assert_eq!(parsed, shape);

        let json = serde_json::to_string(&shape)
            .map_err(|e| TestCaseError::fail(format!("serialize failed: {e}")))?;
        prop_assert_eq!(&json, &format!("\"{wire}\""));
        let decoded: HostingShape = serde_json::from_str(&json)
            .map_err(|e| TestCaseError::fail(format!("deserialize failed: {e}")))?;
        prop_assert_eq!(decoded, shape);

        let ob = shape.obligations();
        prop_assert_eq!(ob.shape, shape);
        prop_assert!(ob.allows_custom_encrypted_relay);
        prop_assert!(ob.preserves_world_id_on_graduation);
        prop_assert_eq!(
            ob.requires_central_hosted_custody,
            shape == HostingShape::HostedBackstop
        );
        prop_assert_eq!(
            ob.supports_multi_instance_pool,
            matches!(shape, HostingShape::CommunityHub | HostingShape::HostedBackstop)
        );
        prop_assert_eq!(ob.requires_endpoint_ticket, shape != HostingShape::SoloLan);

        prop_assert!(HostingShape::from_str(&bad_raw).is_err());
    }

    #[test]
    fn prop_graduation_invariants_preserve_identity_and_detect_drift(
        world_id in "[a-z][a-z0-9_-]{1,20}",
        schema in "[a-z][a-z0-9./_-]{1,20}",
        caps in arb_caps(),
        before_shape in arb_hosting_shape(),
        after_shape in arb_hosting_shape(),
        extra_cap in "[a-z]{1,10}",
    ) {
        let before = GraduationSnapshot {
            world_id: world_id.clone(),
            journal_schema: schema.clone(),
            capabilities: caps.clone(),
            shape: before_shape,
        };
        let after = GraduationSnapshot {
            world_id: world_id.clone(),
            journal_schema: schema.clone(),
            capabilities: caps.clone(),
            shape: after_shape,
        };
        prop_assert_eq!(verify_graduation_invariants(&before, &after), Ok(()));

        // Mutating world_id must fail with WorldIdChanged.
        let mut drifted_world = after.clone();
        drifted_world.world_id = format!("{world_id}-x");
        prop_assert_eq!(
            verify_graduation_invariants(&before, &drifted_world),
            Err(GraduationError::WorldIdChanged {
                before: world_id.clone(),
                after: drifted_world.world_id,
            })
        );

        // Mutating journal_schema must fail with JournalSchemaChanged.
        let mut drifted_schema = after.clone();
        drifted_schema.journal_schema = format!("{schema}-v2");
        prop_assert_eq!(
            verify_graduation_invariants(&before, &drifted_schema),
            Err(GraduationError::JournalSchemaChanged {
                before: schema,
                after: drifted_schema.journal_schema,
            })
        );

        // Mutating capabilities must fail with CapabilitiesChanged.
        let mut drifted_caps = after.clone();
        let added = format!("cap-{extra_cap}-unique");
        if drifted_caps.capabilities.insert(added) {
            prop_assert_eq!(
                verify_graduation_invariants(&before, &drifted_caps),
                Err(GraduationError::CapabilitiesChanged)
            );
        }

        // Empty/whitespace world_id or journal_schema must fail with EmptyField.
        let mut empty_world = after.clone();
        empty_world.world_id = "   ".to_owned();
        prop_assert_eq!(
            verify_graduation_invariants(&before, &empty_world),
            Err(GraduationError::EmptyField { field: "world_id" })
        );
        let mut empty_schema = after;
        empty_schema.journal_schema = String::new();
        prop_assert_eq!(
            verify_graduation_invariants(&before, &empty_schema),
            Err(GraduationError::EmptyField {
                field: "journal_schema",
            })
        );
    }

    #[test]
    fn prop_persistence_class_policy_bridge_and_pass4_ownership_invariant(
        class in arb_persistence_class(),
        pinned_by in any::<[u8; 32]>(),
        instance_id in "[a-z][a-z0-9_-]{1,18}",
    ) {
        let policy = pool_class_to_default_policy(&class, pinned_by);
        prop_assert!(assert_policy_ownership_invariant(&policy).is_ok());

        let scope = policy_durability_ownership_scope(&policy);
        match &class {
            InstancePersistenceClass::Ephemeral => {
                prop_assert_eq!(scope, OwnershipScope::WorldSession);
            }
            InstancePersistenceClass::AutoSaved { .. }
            | InstancePersistenceClass::PinnedPermanent { .. } => {
                prop_assert_eq!(scope, OwnershipScope::LocalOwner);
            }
        }

        if let InstancePersistencePolicy::PinnedPermanent {
            pin_reason,
            pinned_by: resolved_actor,
            ..
        } = &policy
        {
            prop_assert_ne!(*resolved_actor, [0_u8; 32]);
            prop_assert!(!pin_reason.trim().is_empty());
        }

        let roundtripped = policy_to_pool_class(&policy, &instance_id);
        prop_assert_eq!(roundtripped.kind_str(), class.kind_str());
        prop_assert_eq!(
            roundtripped.is_pinned_permanent(),
            class.is_pinned_permanent()
        );
        if let InstancePersistenceClass::AutoSaved {
            checkpoint_interval_secs,
        } = roundtripped
        {
            prop_assert!(checkpoint_interval_secs >= 1);
        }
    }

    #[test]
    fn prop_descriptor_utilization_and_idle_drain_bounds(
        active_players in any::<u32>(),
        max_players in any::<u32>(),
        active_spectators in any::<u32>(),
        last_activity_ms in any::<u64>(),
        now_ms in any::<u64>(),
        idle_drain_after_ms in any::<u64>(),
    ) {
        let desc = GameInstanceDescriptor {
            instance_id: "chess-inst-1".to_owned(),
            world_id: "world-chess-1".to_owned(),
            app_id: "chess".to_owned(),
            title: "Chess".to_owned(),
            host_node: "node-a".to_owned(),
            hosting_shape: HostingShape::CommunityHub,
            persistence: InstancePersistenceClass::Ephemeral,
            active_players,
            max_players,
            active_spectators,
            last_sequence: 0,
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

        let idle = desc.is_idle_for_drain(now_ms, idle_drain_after_ms);
        let expected_idle = active_players == 0
            && active_spectators == 0
            && now_ms.saturating_sub(last_activity_ms) >= idle_drain_after_ms;
        prop_assert_eq!(idle, expected_idle);
    }

    #[test]
    fn prop_orchestrator_next_instance_seq_monotonic_and_clamped(
        updates in prop::collection::vec(any::<u64>(), 0..32),
    ) {
        let mut orch = InstancePoolOrchestrator::new("node-1", InstancePoolConfig::default());
        prop_assert_eq!(orch.next_instance_seq(), 1);
        let mut expected = 1_u64;
        for val in updates {
            orch.set_next_instance_seq(val);
            expected = expected.max(val.max(1));
            prop_assert_eq!(orch.next_instance_seq(), expected);
            prop_assert!(orch.next_instance_seq() >= 1);
        }
    }
}
