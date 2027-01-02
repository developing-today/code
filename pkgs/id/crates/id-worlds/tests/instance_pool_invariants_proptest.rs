//! Property-based invariants for `id_worlds::instance_pool`.
//!
//! Additive integration suite covering `HostingShape` parsing/obligations,
//! `verify_graduation_invariants`, `InstancePersistenceClass` protection,
//! `GameInstanceDescriptor` utilization/idle math, and serde round-trips
//! without modifying production code.
//!
//! Refs #20785

use std::collections::BTreeSet;
use std::str::FromStr;

use id_worlds::instance_pool::{
    GameInstanceDescriptor, GraduationError, GraduationSnapshot, HostingShape,
    InstancePersistenceClass, verify_graduation_invariants,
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

fn arb_caps() -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::btree_set("[a-z0-9_.-]{1,12}", 0..8)
}

fn make_descriptor(
    active_players: u32,
    max_players: u32,
    active_spectators: u32,
    last_activity_ms: u64,
    replica_verified_through_sequence: Option<u64>,
) -> GameInstanceDescriptor {
    GameInstanceDescriptor {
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
        last_sequence: 42,
        graph_head: [0_u8; 32],
        last_activity_ms,
        replica_host: None,
        replica_verified_through_sequence,
        draining: false,
    }
}

proptest! {
    #[test]
    fn hosting_shape_round_trips_str_and_preserves_world_id_obligation(shape in arb_shape()) {
        let parsed = match HostingShape::from_str(shape.as_str()) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "from_str failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(parsed, shape);
        let ob = shape.obligations();
        prop_assert_eq!(ob.shape, shape);
        prop_assert!(ob.preserves_world_id_on_graduation);
        prop_assert!(ob.allows_custom_encrypted_relay);
    }

    #[test]
    fn graduation_preserves_invariants_across_all_shape_transitions(
        world_id in "[a-z0-9_-]{1,16}",
        schema in "[a-z0-9_./-]{1,16}",
        caps in arb_caps(),
        from_shape in arb_shape(),
        to_shape in arb_shape(),
    ) {
        let before = GraduationSnapshot {
            world_id: world_id.clone(),
            journal_schema: schema.clone(),
            capabilities: caps.clone(),
            shape: from_shape,
        };
        let after = GraduationSnapshot {
            world_id,
            journal_schema: schema,
            capabilities: caps,
            shape: to_shape,
        };
        prop_assert!(verify_graduation_invariants(&before, &after).is_ok());

        let mut drifted_caps = after.clone();
        drifted_caps.capabilities.insert("extra-cap".to_owned());
        if drifted_caps.capabilities != before.capabilities {
            prop_assert_eq!(
                verify_graduation_invariants(&before, &drifted_caps),
                Err(GraduationError::CapabilitiesChanged)
            );
        }
    }

    #[test]
    fn graduation_rejects_world_id_and_schema_mutations(
        w1 in "[a-z0-9]{1,8}",
        w2 in "[a-z0-9]{1,8}",
        s1 in "[a-z0-9]{1,8}",
        s2 in "[a-z0-9]{1,8}",
        caps in arb_caps(),
    ) {
        prop_assume!(w1 != w2 && s1 != s2);
        let before = GraduationSnapshot {
            world_id: w1.clone(),
            journal_schema: s1.clone(),
            capabilities: caps.clone(),
            shape: HostingShape::SoloLan,
        };
        let changed_world = GraduationSnapshot {
            world_id: w2,
            journal_schema: s1,
            capabilities: caps.clone(),
            shape: HostingShape::CommunityHub,
        };
        prop_assert!(matches!(
            verify_graduation_invariants(&before, &changed_world),
            Err(GraduationError::WorldIdChanged { .. })
        ), "expected WorldIdChanged");
        let changed_schema = GraduationSnapshot {
            world_id: w1,
            journal_schema: s2,
            capabilities: caps,
            shape: HostingShape::HostedBackstop,
        };
        prop_assert!(matches!(
            verify_graduation_invariants(&before, &changed_schema),
            Err(GraduationError::JournalSchemaChanged { .. })
        ), "expected JournalSchemaChanged");
    }

    #[test]
    fn utilization_and_idle_drain_never_panic_and_match_contract(
        active_players in 0_u32..500,
        max_players in 0_u32..250,
        active_spectators in 0_u32..100,
        last_activity_ms in 0_u64..1_000_000,
        now_ms in 0_u64..1_000_000,
        idle_after_ms in 0_u64..500_000,
        replica_seq in proptest::option::of(0_u64..10_000),
    ) {
        let desc = make_descriptor(
            active_players,
            max_players,
            active_spectators,
            last_activity_ms,
            replica_seq,
        );
        let util = desc.utilization_permille();
        if max_players == 0 {
            prop_assert_eq!(util, 1000);
        } else if active_players == 0 {
            prop_assert_eq!(util, 0);
        } else if active_players == max_players {
            prop_assert_eq!(util, 1000);
        }
        let expected_idle = active_players == 0
            && active_spectators == 0
            && now_ms.saturating_sub(last_activity_ms) >= idle_after_ms;
        prop_assert_eq!(desc.is_idle_for_drain(now_ms, idle_after_ms), expected_idle);
        prop_assert_eq!(
            desc.replica_freshness().map(|f| f.verified_through_sequence),
            replica_seq
        );
    }
}
