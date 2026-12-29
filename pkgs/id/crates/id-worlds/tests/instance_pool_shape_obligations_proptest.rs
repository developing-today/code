//! Property-based tests for `id_worlds::instance_pool` hosting-shape obligations,
//! graduation invariant verification, persistence classes, utilization/idle-drain
//! arithmetic, and strict serde contracts (Refs #20785).

use std::collections::BTreeSet;
use std::str::FromStr;

use id_worlds::instance_pool::{
    DrainCheckpointHook, GameInstanceDescriptor, GraduationError, GraduationSnapshot, HostingShape,
    InstancePersistenceClass, InstancePoolConfig, ShapeObligations, verify_graduation_invariants,
};
use proptest::prelude::*;

fn arb_shape() -> impl Strategy<Value = HostingShape> {
    prop_oneof![
        Just(HostingShape::SoloLan),
        Just(HostingShape::FriendTicket),
        Just(HostingShape::CommunityHub),
        Just(HostingShape::HostedBackstop),
    ]
}

fn arb_persistence() -> impl Strategy<Value = InstancePersistenceClass> {
    prop_oneof![
        Just(InstancePersistenceClass::Ephemeral),
        any::<u64>().prop_map(
            |checkpoint_interval_secs| InstancePersistenceClass::AutoSaved {
                checkpoint_interval_secs,
            }
        ),
        ("[a-z0-9_-]{1,16}", prop::option::of("[a-z0-9_-]{1,16}")).prop_map(
            |(gc_pin_id, lease_id)| InstancePersistenceClass::PinnedPermanent {
                gc_pin_id,
                lease_id,
            }
        ),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `HostingShape` parses canonically from `as_str()`, hyphenated forms, and
    /// case/whitespace variations, rejects unknown strings, and exposes monotonic
    /// `ShapeObligations` with strict `deny_unknown_fields` JSON serde.
    #[test]
    fn prop_hosting_shape_parse_roundtrip_and_monotonic_obligations(
        shape in arb_shape(),
        bad_raw in "[0-9]{1,8}[x-z]{2,6}",
        extra_key in "[a-z]{3,10}",
    ) {
        let canonical = shape.as_str();
        prop_assert_eq!(HostingShape::from_str(canonical), Ok(shape));
        let hyphenated = format!("  {}  ", canonical.replace('_', "-").to_ascii_uppercase());
        prop_assert_eq!(HostingShape::from_str(&hyphenated), Ok(shape));
        prop_assert!(HostingShape::from_str(&bad_raw).is_err());

        let ob = shape.obligations();
        prop_assert_eq!(ob.shape, shape);
        prop_assert!(ob.allows_custom_encrypted_relay);
        prop_assert!(ob.preserves_world_id_on_graduation);
        prop_assert_eq!(ob.requires_endpoint_ticket, shape >= HostingShape::FriendTicket);
        prop_assert_eq!(ob.supports_multi_instance_pool, shape >= HostingShape::CommunityHub);
        prop_assert_eq!(ob.requires_central_hosted_custody, shape == HostingShape::HostedBackstop);

        let val_res = serde_json::to_value(ob);
        prop_assert!(val_res.is_ok());
        if let Ok(mut val) = val_res {
            let decoded: Result<ShapeObligations, _> = serde_json::from_value(val.clone());
            prop_assert_eq!(decoded.ok(), Some(ob));
            if let Some(obj) = val.as_object_mut() {
                obj.insert(format!("extra_{extra_key}"), serde_json::Value::Bool(true));
                let rejected: Result<ShapeObligations, _> = serde_json::from_value(val);
                prop_assert!(rejected.is_err());
            }
        }
    }

    /// `verify_graduation_invariants` succeeds across any pair of hosting shapes
    /// when `world_id`, `journal_schema`, and `capabilities` are preserved, and
    /// returns the exact typed `GraduationError` when any invariant is violated.
    #[test]
    fn prop_verify_graduation_invariants_accepts_shape_change_and_rejects_drift(
        world_id in "[a-z0-9_-]{1,16}",
        alt_world_id in "[a-z0-9_-]{1,16}",
        journal_schema in "[a-z0-9./_-]{1,20}",
        alt_schema in "[a-z0-9./_-]{1,20}",
        caps in prop::collection::btree_set("[a-z0-9._-]{1,12}", 0..8),
        extra_cap in "[a-z]{13,18}",
        before_shape in arb_shape(),
        after_shape in arb_shape(),
    ) {
        let before = GraduationSnapshot {
            world_id: world_id.clone(),
            journal_schema: journal_schema.clone(),
            capabilities: caps.clone(),
            shape: before_shape,
        };
        let after_ok = GraduationSnapshot {
            world_id: world_id.clone(),
            journal_schema: journal_schema.clone(),
            capabilities: caps.clone(),
            shape: after_shape,
        };
        prop_assert_eq!(verify_graduation_invariants(&before, &after_ok), Ok(()));

        // Empty world_id fails with EmptyField { field: "world_id" }.
        let mut empty_world = after_ok.clone();
        empty_world.world_id = "   ".to_owned();
        prop_assert_eq!(
            verify_graduation_invariants(&before, &empty_world),
            Err(GraduationError::EmptyField { field: "world_id" })
        );

        // Empty journal_schema fails with EmptyField { field: "journal_schema" }.
        let mut empty_schema = after_ok.clone();
        empty_schema.journal_schema = "\t ".to_owned();
        prop_assert_eq!(
            verify_graduation_invariants(&before, &empty_schema),
            Err(GraduationError::EmptyField {
                field: "journal_schema"
            })
        );

        // Mutated world_id fails with WorldIdChanged.
        if alt_world_id != world_id {
            let mut changed_world = after_ok.clone();
            changed_world.world_id = alt_world_id.clone();
            prop_assert_eq!(
                verify_graduation_invariants(&before, &changed_world),
                Err(GraduationError::WorldIdChanged {
                    before: world_id.clone(),
                    after: alt_world_id,
                })
            );
        }

        // Mutated journal_schema fails with JournalSchemaChanged.
        if alt_schema != journal_schema {
            let mut changed_schema = after_ok.clone();
            changed_schema.journal_schema = alt_schema.clone();
            prop_assert_eq!(
                verify_graduation_invariants(&before, &changed_schema),
                Err(GraduationError::JournalSchemaChanged {
                    before: journal_schema,
                    after: alt_schema,
                })
            );
        }

        // Mutated capabilities fail with CapabilitiesChanged.
        let mut drifted_caps: BTreeSet<String> = caps;
        drifted_caps.insert(extra_cap);
        let mut changed_caps = after_ok;
        changed_caps.capabilities = drifted_caps;
        prop_assert_eq!(
            verify_graduation_invariants(&before, &changed_caps),
            Err(GraduationError::CapabilitiesChanged)
        );
    }

    /// `InstancePersistenceClass` labels, `is_pinned_permanent`, JSON round-trip,
    /// and `DrainCheckpointHook` strict JSON serde hold across arbitrary values.
    #[test]
    fn prop_persistence_class_labels_and_checkpoint_hook_serde(
        persistence in arb_persistence(),
        world_name in "[a-z0-9_-]{1,16}",
        instance_id in "[a-z0-9_-]{1,16}",
        last_sequence in any::<u64>(),
        graph_head in any::<[u8; 32]>(),
        extra_key in "[a-z]{3,10}",
    ) {
        let expected_pinned = matches!(persistence, InstancePersistenceClass::PinnedPermanent { .. });
        prop_assert_eq!(persistence.is_pinned_permanent(), expected_pinned);
        prop_assert!(matches!(
            persistence.kind_str(),
            "ephemeral" | "auto_saved" | "pinned_permanent"
        ));

        let encoded = serde_json::to_vec(&persistence);
        prop_assert!(encoded.is_ok());
        if let Ok(bytes) = encoded {
            let decoded: Result<InstancePersistenceClass, _> = serde_json::from_slice(&bytes);
            prop_assert_eq!(decoded.ok(), Some(persistence));
        }

        let hook = DrainCheckpointHook {
            world_name,
            instance_id,
            last_sequence,
            graph_head,
        };
        let hook_val = serde_json::to_value(&hook);
        prop_assert!(hook_val.is_ok());
        if let Ok(mut val) = hook_val {
            let decoded: Result<DrainCheckpointHook, _> = serde_json::from_value(val.clone());
            prop_assert_eq!(decoded.ok(), Some(hook));
            if let Some(obj) = val.as_object_mut() {
                obj.insert(format!("unknown_{extra_key}"), serde_json::Value::Null);
                let rejected: Result<DrainCheckpointHook, _> = serde_json::from_value(val);
                prop_assert!(rejected.is_err());
            }
        }
    }

    /// `GameInstanceDescriptor::utilization_permille`, `replica_freshness`, and
    /// `is_idle_for_drain` remain overflow-free and obey boundary contracts.
    #[test]
    fn prop_game_instance_utilization_freshness_and_idle_drain(
        active_players in any::<u32>(),
        max_players in any::<u32>(),
        active_spectators in any::<u32>(),
        last_activity_ms in any::<u64>(),
        now_ms in any::<u64>(),
        idle_drain_after_ms in any::<u64>(),
        verified_seq in prop::option::of(any::<u64>()),
    ) {
        let desc = GameInstanceDescriptor {
            instance_id: "inst-1".to_owned(),
            world_id: "world-1".to_owned(),
            app_id: "chess".to_owned(),
            title: "Chess".to_owned(),
            host_node: "node-1".to_owned(),
            hosting_shape: HostingShape::CommunityHub,
            persistence: InstancePersistenceClass::Ephemeral,
            active_players,
            max_players,
            active_spectators,
            last_sequence: 42,
            graph_head: [7u8; 32],
            last_activity_ms,
            replica_host: None,
            replica_verified_through_sequence: verified_seq,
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

        let freshness = desc.replica_freshness();
        prop_assert_eq!(
            freshness.map(|f| f.verified_through_sequence),
            verified_seq
        );

        let expected_idle = active_players == 0
            && active_spectators == 0
            && now_ms.saturating_sub(last_activity_ms) >= idle_drain_after_ms;
        prop_assert_eq!(desc.is_idle_for_drain(now_ms, idle_drain_after_ms), expected_idle);
    }

    /// `InstancePoolConfig` round-trips cleanly through JSON and rejects unknown fields.
    #[test]
    fn prop_instance_pool_config_serde_and_deny_unknown_fields(
        max_local in 0usize..1024usize,
        scale_out in 0u32..2000u32,
        idle_ms in any::<u64>(),
        max_replica_lag in any::<u64>(),
        max_spill_lag in any::<u64>(),
        extra_key in "[a-z]{3,10}",
    ) {
        let cfg = InstancePoolConfig {
            max_local_instances_per_app: max_local,
            scale_out_utilization_permille: scale_out,
            idle_drain_after_ms: idle_ms,
            max_replica_lag_sequences: max_replica_lag,
            max_spill_catch_up_lag: max_spill_lag,
            ..InstancePoolConfig::default()
        };
        let val_res = serde_json::to_value(&cfg);
        prop_assert!(val_res.is_ok());
        if let Ok(mut val) = val_res {
            let decoded: Result<InstancePoolConfig, _> = serde_json::from_value(val.clone());
            prop_assert_eq!(decoded.ok(), Some(cfg));
            if let Some(obj) = val.as_object_mut() {
                obj.insert(format!("extra_{extra_key}"), serde_json::Value::Bool(false));
                let rejected: Result<InstancePoolConfig, _> = serde_json::from_value(val);
                prop_assert!(rejected.is_err());
            }
        }
    }
}
