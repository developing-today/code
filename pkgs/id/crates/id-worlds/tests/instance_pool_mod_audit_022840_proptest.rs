//! Property-based audit tests for `id_worlds::instance_pool` core contracts.
//!
//! Producer run: `20261228-022840` (`Gemini`, generic runtime name only).
//! Verifies `HostingShape` parsing/ordering/obligations, `verify_graduation_invariants`,
//! `InstancePersistenceClass` serialization, and `GameInstanceDescriptor` math/drain bounds.

use std::str::FromStr;

use id_worlds::instance_pool::{
    DrainCheckpointHook, GameInstanceDescriptor, GraduationError, GraduationSnapshot,
    HostingShape, InstancePersistenceClass, InstancePoolConfig, verify_graduation_invariants,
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

fn non_empty_id_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9][a-zA-Z0-9._-]{0,31}"
}

fn persistence_class_strategy() -> impl Strategy<Value = InstancePersistenceClass> {
    prop_oneof![
        Just(InstancePersistenceClass::Ephemeral),
        any::<u64>().prop_map(|checkpoint_interval_secs| {
            InstancePersistenceClass::AutoSaved {
                checkpoint_interval_secs,
            }
        }),
        (non_empty_id_strategy(), prop::option::of(non_empty_id_strategy())).prop_map(
            |(gc_pin_id, lease_id)| InstancePersistenceClass::PinnedPermanent {
                gc_pin_id,
                lease_id,
            }
        ),
    ]
}

proptest! {
    /// Every `HostingShape` round-trips through `as_str` / `FromStr` (including
    /// uppercase and hyphenated forms) and JSON, and always preserves `world_id`
    /// on graduation and allows custom encrypted relays.
    #[test]
    fn prop_hosting_shape_parsing_json_and_obligations(shape in shape_strategy()) {
        let s = shape.as_str();
        let Ok(parsed_exact) = HostingShape::from_str(s) else {
            return Err(TestCaseError::fail("as_str failed to parse"));
        };
        prop_assert_eq!(parsed_exact, shape);

        let hyphenated = format!("  {}  ", s.replace('_', "-").to_ascii_uppercase());
        let Ok(parsed_hyphen) = HostingShape::from_str(&hyphenated) else {
            return Err(TestCaseError::fail("hyphenated uppercase shape failed to parse"));
        };
        prop_assert_eq!(parsed_hyphen, shape);

        let Ok(json) = serde_json::to_string(&shape) else {
            return Err(TestCaseError::fail("HostingShape serialize failed"));
        };
        let Ok(decoded) = serde_json::from_str::<HostingShape>(&json) else {
            return Err(TestCaseError::fail("HostingShape deserialize failed"));
        };
        prop_assert_eq!(decoded, shape);

        let ob = shape.obligations();
        prop_assert_eq!(ob.shape, shape);
        prop_assert!(ob.preserves_world_id_on_graduation);
        prop_assert!(ob.allows_custom_encrypted_relay);
        prop_assert_eq!(ob.requires_endpoint_ticket, shape >= HostingShape::FriendTicket);
        prop_assert_eq!(ob.supports_multi_instance_pool, shape >= HostingShape::CommunityHub);
        prop_assert_eq!(ob.requires_central_hosted_custody, shape == HostingShape::HostedBackstop);
    }

    /// `verify_graduation_invariants` accepts any shape transition that preserves
    /// non-empty `world_id`, `journal_schema`, and `capabilities`, and rejects
    /// empty fields or mutations with the exact matching `GraduationError`.
    #[test]
    fn prop_verify_graduation_invariants_exact_errors(
        world_id in non_empty_id_strategy(),
        journal_schema in non_empty_id_strategy(),
        capabilities in proptest::collection::btree_set("[a-z]{1,12}", 0..8),
        before_shape in shape_strategy(),
        after_shape in shape_strategy(),
    ) {
        let before = GraduationSnapshot {
            world_id: world_id.clone(),
            journal_schema: journal_schema.clone(),
            capabilities: capabilities.clone(),
            shape: before_shape,
        };
        let after = GraduationSnapshot {
            world_id: world_id.clone(),
            journal_schema: journal_schema.clone(),
            capabilities: capabilities.clone(),
            shape: after_shape,
        };
        prop_assert_eq!(verify_graduation_invariants(&before, &after), Ok(()));

        let mut empty_world = after.clone();
        empty_world.world_id = "   ".to_owned();
        prop_assert_eq!(
            verify_graduation_invariants(&before, &empty_world),
            Err(GraduationError::EmptyField { field: "world_id" })
        );

        let mut empty_schema = after.clone();
        empty_schema.journal_schema = String::new();
        prop_assert_eq!(
            verify_graduation_invariants(&before, &empty_schema),
            Err(GraduationError::EmptyField { field: "journal_schema" })
        );

        let mut changed_world = after.clone();
        changed_world.world_id = format!("{world_id}-next");
        prop_assert_eq!(
            verify_graduation_invariants(&before, &changed_world),
            Err(GraduationError::WorldIdChanged {
                before: world_id,
                after: changed_world.world_id,
            })
        );

        let mut changed_schema = after.clone();
        changed_schema.journal_schema = format!("{journal_schema}-v2");
        prop_assert_eq!(
            verify_graduation_invariants(&before, &changed_schema),
            Err(GraduationError::JournalSchemaChanged {
                before: journal_schema,
                after: changed_schema.journal_schema,
            })
        );

        let mut changed_caps = after;
        changed_caps.capabilities.insert("extra_cap_022840".to_owned());
        prop_assert_eq!(
            verify_graduation_invariants(&before, &changed_caps),
            Err(GraduationError::CapabilitiesChanged)
        );
    }

    /// `InstancePersistenceClass` round-trips through tagged JSON, and its
    /// `is_pinned_permanent` / `kind_str` accessors stay consistent.
    #[test]
    fn prop_persistence_class_json_and_accessors(class in persistence_class_strategy()) {
        let Ok(json) = serde_json::to_string(&class) else {
            return Err(TestCaseError::fail("InstancePersistenceClass serialize failed"));
        };
        let Ok(decoded) = serde_json::from_str::<InstancePersistenceClass>(&json) else {
            return Err(TestCaseError::fail("InstancePersistenceClass deserialize failed"));
        };
        prop_assert_eq!(&decoded, &class);

        match class {
            InstancePersistenceClass::Ephemeral => {
                prop_assert!(!decoded.is_pinned_permanent());
                prop_assert_eq!(decoded.kind_str(), "ephemeral");
            }
            InstancePersistenceClass::AutoSaved { .. } => {
                prop_assert!(!decoded.is_pinned_permanent());
                prop_assert_eq!(decoded.kind_str(), "auto_saved");
            }
            InstancePersistenceClass::PinnedPermanent { .. } => {
                prop_assert!(decoded.is_pinned_permanent());
                prop_assert_eq!(decoded.kind_str(), "pinned_permanent");
            }
        }
    }

    /// `GameInstanceDescriptor::utilization_permille` never panics across the
    /// full `u32` domain, fails closed to `1000` when `max_players == 0`, and
    /// `is_idle_for_drain` enforces zero players, zero spectators, and saturating
    /// elapsed idle time.
    #[test]
    fn prop_descriptor_utilization_and_idle_drain(
        active_players in any::<u32>(),
        max_players in any::<u32>(),
        active_spectators in any::<u32>(),
        last_activity_ms in any::<u64>(),
        now_ms in any::<u64>(),
        idle_drain_after_ms in any::<u64>(),
        replica_seq in prop::option::of(any::<u64>()),
    ) {
        let desc = GameInstanceDescriptor {
            instance_id: "inst-1".to_owned(),
            world_id: "world-1".to_owned(),
            app_id: "chess".to_owned(),
            title: "Chess".to_owned(),
            host_node: "node-a".to_owned(),
            hosting_shape: HostingShape::CommunityHub,
            persistence: InstancePersistenceClass::Ephemeral,
            active_players,
            max_players,
            active_spectators,
            last_sequence: 10,
            graph_head: [0u8; 32],
            last_activity_ms,
            replica_host: None,
            replica_verified_through_sequence: replica_seq,
            draining: false,
        };

        let util = desc.utilization_permille();
        if max_players == 0 {
            prop_assert_eq!(util, 1000);
        } else {
            let expected = u32::try_from(
                u64::from(active_players) * 1000 / u64::from(max_players),
            )
            .unwrap_or(u32::MAX);
            prop_assert_eq!(util, expected);
        }

        let expected_idle = active_players == 0
            && active_spectators == 0
            && now_ms.saturating_sub(last_activity_ms) >= idle_drain_after_ms;
        prop_assert_eq!(
            desc.is_idle_for_drain(now_ms, idle_drain_after_ms),
            expected_idle
        );

        prop_assert_eq!(
            desc.replica_freshness().map(|rf| rf.verified_through_sequence),
            replica_seq
        );
    }

    /// `DrainCheckpointHook` and `InstancePoolConfig` round-trip through JSON
    /// and enforce `#[serde(deny_unknown_fields)]`.
    #[test]
    fn prop_hook_and_config_json_roundtrip_and_deny_unknown(
        world_name in non_empty_id_strategy(),
        instance_id in non_empty_id_strategy(),
        last_sequence in any::<u64>(),
        graph_head in any::<[u8; 32]>(),
    ) {
        let hook = DrainCheckpointHook {
            world_name,
            instance_id,
            last_sequence,
            graph_head,
        };
        let Ok(json) = serde_json::to_string(&hook) else {
            return Err(TestCaseError::fail("DrainCheckpointHook serialize failed"));
        };
        let Ok(decoded) = serde_json::from_str::<DrainCheckpointHook>(&json) else {
            return Err(TestCaseError::fail("DrainCheckpointHook deserialize failed"));
        };
        prop_assert_eq!(decoded, hook);

        let with_unknown = format!(
            "{},"unexpected_field":1}}",
            json.trim_end_matches("}")
        );
        prop_assert!(serde_json::from_str::<DrainCheckpointHook>(&with_unknown).is_err());

        let cfg = InstancePoolConfig::default();
        let Ok(cfg_json) = serde_json::to_string(&cfg) else {
            return Err(TestCaseError::fail("InstancePoolConfig serialize failed"));
        };
        let Ok(cfg_decoded) = serde_json::from_str::<InstancePoolConfig>(&cfg_json) else {
            return Err(TestCaseError::fail("InstancePoolConfig deserialize failed"));
        };
        prop_assert_eq!(cfg_decoded, cfg);
    }
}
