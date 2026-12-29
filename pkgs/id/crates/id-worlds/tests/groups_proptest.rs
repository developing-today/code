#![allow(missing_docs)]

use std::collections::BTreeMap;

use id_worlds::groups::worlds::{Isolation, Markers, Worlds};
use id_worlds::groups::{Key, Role};
use proptest::prelude::*;

fn role_strategy() -> impl Strategy<Value = Role> {
    prop_oneof![
        Just(Role::Pull),
        Just(Role::Read),
        Just(Role::Write),
        Just(Role::Manage),
        Just(Role::Admin),
    ]
}

fn world_name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,18}".prop_map(|s| s)
}

fn isolation_strategy() -> impl Strategy<Value = Isolation> {
    prop_oneof![Just(Isolation::Isolated), Just(Isolation::Unisolated)]
}

proptest! {
    #[test]
    fn isolation_as_str_default_and_json_roundtrip(iso in isolation_strategy()) {
        prop_assert_eq!(Isolation::default(), Isolation::Isolated);
        let expected_str = match iso {
            Isolation::Isolated => "isolated",
            Isolation::Unisolated => "unisolated",
        };
        prop_assert_eq!(iso.as_str(), expected_str);

        let json_res = serde_json::to_string(&iso);
        prop_assert!(json_res.is_ok());
        if let Ok(json) = json_res {
            let expected_json = format!("\"{expected_str}\"");
            prop_assert_eq!(json.as_str(), expected_json.as_str());
            let decoded: Result<Isolation, _> = serde_json::from_str(&json);
            prop_assert_eq!(decoded.ok(), Some(iso));
        }
    }

    #[test]
    fn markers_default_is_isolated_with_cross_write_disabled(world in world_name_strategy()) {
        let def = Markers::default();
        prop_assert_eq!(def.isolation, Isolation::Isolated);
        prop_assert!(!def.cross_write);

        let empty = Worlds::empty();
        prop_assert_eq!(empty.markers(&world), def);
    }

    #[test]
    fn worlds_empty_fails_closed_for_any_actor_and_role(
        world in world_name_strategy(),
        actor in any::<Key>(),
        role in role_strategy(),
        keys in prop::collection::vec(any::<Key>(), 0..8),
    ) {
        let worlds = Worlds::empty();
        prop_assert!(worlds.projection(&world).is_none());
        prop_assert!(!worlds.holds_here(&world, actor, role));
        prop_assert!(!worlds.may_act(&world, actor, role));
        prop_assert!(worlds.authority(&world, &keys).is_empty());
    }

    #[test]
    fn worlds_fold_empty_event_streams_preserves_markers_and_denies_actions(
        entries in prop::collection::btree_map(
            world_name_strategy(),
            (isolation_strategy(), any::<bool>()),
            1..6,
        ),
        probe_actor in any::<Key>(),
        probe_role in role_strategy(),
    ) {
        let mut events = BTreeMap::new();
        let mut markers = BTreeMap::new();
        for (world, (isolation, cross_write)) in &entries {
            events.insert(world.clone(), Vec::new());
            markers.insert(
                world.clone(),
                Markers {
                    isolation: *isolation,
                    cross_write: *cross_write,
                },
            );
        }

        let folded = Worlds::fold(&events, markers.clone());
        prop_assert!(folded.is_ok());
        if let Ok(worlds) = folded {
            for (world, expected_markers) in &markers {
                prop_assert!(worlds.projection(world).is_some());
                prop_assert_eq!(worlds.markers(world), *expected_markers);
                prop_assert!(!worlds.holds_here(world, probe_actor, probe_role));
                prop_assert!(!worlds.may_act(world, probe_actor, probe_role));
                prop_assert!(worlds.authority(world, &[probe_actor]).is_empty());
            }
        }
    }

    #[test]
    fn unknown_world_markers_always_fall_back_to_isolated_default(
        known in world_name_strategy(),
        unknown in world_name_strategy(),
        iso in isolation_strategy(),
        cross_write in any::<bool>(),
    ) {
        prop_assume!(known != unknown);
        let mut events = BTreeMap::new();
        events.insert(known.clone(), Vec::new());
        let mut markers = BTreeMap::new();
        markers.insert(
            known.clone(),
            Markers {
                isolation: iso,
                cross_write,
            },
        );

        let folded = Worlds::fold(&events, markers);
        prop_assert!(folded.is_ok());
        if let Ok(worlds) = folded {
            prop_assert_eq!(worlds.markers(&unknown), Markers::default());
            prop_assert!(worlds.projection(&unknown).is_none());
        }
    }
}
