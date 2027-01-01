//! Property-based edge-case tests for `id_worlds::instance_pool`
//! hosting shapes, graduation invariants, persistence classes, and utilization/idle bounds.

use std::str::FromStr;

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

fn make_descriptor(
    active_players: u32,
    max_players: u32,
    active_spectators: u32,
    last_activity_ms: u64,
    verified_seq: Option<u64>,
) -> GameInstanceDescriptor {
    GameInstanceDescriptor {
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
        graph_head: [0u8; 32],
        last_activity_ms,
        replica_host: None,
        replica_verified_through_sequence: verified_seq,
        draining: false,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn hosting_shape_round_trips_and_obligations_preserve_world_id(
        shape in shape_strategy(),
        bad_raw in "invalid-[a-z0-9]{1,12}",
    ) {
        let label = shape.as_str();
        let parsed = HostingShape::from_str(label);
        prop_assert_eq!(parsed, Ok(shape));

        let upper_parsed = HostingShape::from_str(&format!("  {}  ", label.to_uppercase()));
        prop_assert_eq!(upper_parsed, Ok(shape));

        prop_assert!(HostingShape::from_str(&bad_raw).is_err());

        let obligations = shape.obligations();
        prop_assert_eq!(obligations.shape, shape);
        prop_assert!(obligations.allows_custom_encrypted_relay);
        prop_assert!(obligations.preserves_world_id_on_graduation);

        let json = serde_json::to_string(&shape);
        prop_assert!(json.is_ok());
        if let Ok(encoded) = json {
            let decoded: Result<HostingShape, _> = serde_json::from_str(&encoded);
            prop_assert!(decoded.is_ok());
            if let Ok(rt) = decoded {
                prop_assert_eq!(rt, shape);
            }
        }
    }

    #[test]
    fn verify_graduation_invariants_accepts_shape_change_and_rejects_drift(
        world_id in "[a-z][a-z0-9-]{1,16}",
        journal_schema in r"id\.journal/v[1-9]",
        caps in prop::collection::btree_set("[a-z.]{2,12}", 0..8),
        before_shape in shape_strategy(),
        after_shape in shape_strategy(),
    ) {
        let before = GraduationSnapshot {
            world_id: world_id.clone(),
            journal_schema: journal_schema.clone(),
            capabilities: caps.clone(),
            shape: before_shape,
        };
        let after = GraduationSnapshot {
            world_id: world_id.clone(),
            journal_schema: journal_schema.clone(),
            capabilities: caps.clone(),
            shape: after_shape,
        };
        prop_assert_eq!(verify_graduation_invariants(&before, &after), Ok(()));

        // Empty world_id fails
        let mut empty_world = before.clone();
        empty_world.world_id = "   ".to_owned();
        prop_assert_eq!(
            verify_graduation_invariants(&empty_world, &after),
            Err(GraduationError::EmptyField { field: "world_id" })
        );

        // Empty journal_schema fails
        let mut empty_schema = after.clone();
        empty_schema.journal_schema = String::new();
        prop_assert_eq!(
            verify_graduation_invariants(&before, &empty_schema),
            Err(GraduationError::EmptyField {
                field: "journal_schema"
            })
        );

        // Mutated world_id fails
        let mut diff_world = after.clone();
        diff_world.world_id = format!("{world_id}-x");
        // Bind first: prop_assert! stringifies its condition into a format
        // string, where struct-pattern braces are invalid.
        let world_changed = matches!(
            verify_graduation_invariants(&before, &diff_world),
            Err(GraduationError::WorldIdChanged { .. })
        );
        prop_assert!(world_changed);

        // Mutated journal_schema fails
        let mut diff_schema = after.clone();
        diff_schema.journal_schema = format!("{journal_schema}.alt");
        let schema_changed = matches!(
            verify_graduation_invariants(&before, &diff_schema),
            Err(GraduationError::JournalSchemaChanged { .. })
        );
        prop_assert!(schema_changed);

        // Mutated capability set fails
        let mut diff_caps_set = caps;
        diff_caps_set.insert("extra.cap.sentinel".to_owned());
        let mut diff_caps = after;
        diff_caps.capabilities = diff_caps_set;
        prop_assert_eq!(
            verify_graduation_invariants(&before, &diff_caps),
            Err(GraduationError::CapabilitiesChanged)
        );
    }

    #[test]
    fn persistence_class_labels_and_pinning_semantics(
        interval in any::<u64>(),
        pin_id in "[a-z0-9-]{1,16}",
        lease_id in prop::option::of("[a-z0-9-]{1,16}"),
    ) {
        let eph = InstancePersistenceClass::Ephemeral;
        prop_assert!(!eph.is_pinned_permanent());
        prop_assert_eq!(eph.kind_str(), "ephemeral");

        let auto = InstancePersistenceClass::AutoSaved {
            checkpoint_interval_secs: interval,
        };
        prop_assert!(!auto.is_pinned_permanent());
        prop_assert_eq!(auto.kind_str(), "auto_saved");

        let pinned = InstancePersistenceClass::PinnedPermanent {
            gc_pin_id: pin_id,
            lease_id,
        };
        prop_assert!(pinned.is_pinned_permanent());
        prop_assert_eq!(pinned.kind_str(), "pinned_permanent");

        for class in [eph, auto, pinned] {
            let encoded = serde_json::to_string(&class);
            prop_assert!(encoded.is_ok());
            if let Ok(json) = encoded {
                let decoded: Result<InstancePersistenceClass, _> = serde_json::from_str(&json);
                prop_assert!(decoded.is_ok());
                if let Ok(rt) = decoded {
                    prop_assert_eq!(rt, class);
                }
            }
        }
    }

    #[test]
    fn game_instance_descriptor_utilization_idle_and_freshness_bounds(
        active_players in 0u32..500u32,
        max_players in 0u32..500u32,
        active_spectators in 0u32..100u32,
        last_activity_ms in 0u64..1_000_000u64,
        idle_after_ms in 1u64..100_000u64,
        verified_seq in prop::option::of(any::<u64>()),
    ) {
        let desc = make_descriptor(
            active_players,
            max_players,
            active_spectators,
            last_activity_ms,
            verified_seq,
        );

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

        let at_threshold = last_activity_ms.saturating_add(idle_after_ms);
        let expected_idle = active_players == 0 && active_spectators == 0;
        prop_assert_eq!(desc.is_idle_for_drain(at_threshold, idle_after_ms), expected_idle);

        // Before threshold (or clock skew) must never report idle for drain
        let before_threshold = last_activity_ms.saturating_add(idle_after_ms - 1);
        prop_assert!(!desc.is_idle_for_drain(before_threshold, idle_after_ms));
        prop_assert!(!desc.is_idle_for_drain(last_activity_ms.saturating_sub(1), idle_after_ms));
    }
}
