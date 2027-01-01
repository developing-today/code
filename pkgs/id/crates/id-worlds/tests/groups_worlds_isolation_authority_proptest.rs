//! Property-based tests for `id_worlds::groups::worlds` isolation markers, fold defaults, and fail-closed authority.

use std::collections::BTreeMap;

use id_worlds::groups::worlds::{Isolation, Markers, Worlds};
use id_worlds::groups::{Event, Key, Role};
use proptest::prelude::*;

fn arb_isolation() -> impl Strategy<Value = Isolation> {
    prop_oneof![Just(Isolation::Isolated), Just(Isolation::Unisolated)]
}

fn arb_role() -> impl Strategy<Value = Role> {
    prop_oneof![
        Just(Role::Pull),
        Just(Role::Read),
        Just(Role::Write),
        Just(Role::Manage),
        Just(Role::Admin),
    ]
}

fn make_key(byte: u8) -> Key {
    [byte; 32]
}

proptest! {
    #[test]
    fn isolation_as_str_and_serde_round_trip(iso in arb_isolation()) {
        prop_assert_eq!(Isolation::default(), Isolation::Isolated);
        let expected_str = match iso {
            Isolation::Isolated => "isolated",
            Isolation::Unisolated => "unisolated",
        };
        prop_assert_eq!(iso.as_str(), expected_str);

        let encoded = serde_json::to_string(&iso);
        prop_assert!(encoded.is_ok());
        if let Ok(json_str) = encoded {
            prop_assert_eq!(json_str.clone(), format!("\"{expected_str}\""));
            let decoded: Result<Isolation, _> = serde_json::from_str(&json_str);
            prop_assert!(decoded.is_ok());
            if let Ok(roundtrip) = decoded {
                prop_assert_eq!(roundtrip, iso);
            }
        }
    }

    #[test]
    fn empty_worlds_fails_closed_for_all_actors_and_scopes(
        world in "[a-z0-9_-]{1,16}",
        actor_bytes in prop::collection::vec(any::<u8>(), 1..8),
        scope in arb_role(),
    ) {
        let worlds = Worlds::empty();
        prop_assert!(worlds.projection(&world).is_none());
        prop_assert_eq!(worlds.markers(&world), Markers::default());
        prop_assert_eq!(worlds.markers(&world).isolation, Isolation::Isolated);
        prop_assert!(!worlds.markers(&world).cross_write);

        let keys: Vec<Key> = actor_bytes.into_iter().map(make_key).collect();
        for &k in &keys {
            prop_assert!(!worlds.holds_here(&world, k, scope));
            prop_assert!(!worlds.may_act(&world, k, scope));
        }
        prop_assert!(worlds.authority(&world, &keys).is_empty());
    }

    #[test]
    fn fold_preserves_markers_and_defaults_for_unknown_worlds(
        configured in "[a-z]{1,10}",
        unknown in "[A-Z]{1,10}",
        iso in arb_isolation(),
        cross_write in any::<bool>(),
    ) {
        let mut markers = BTreeMap::new();
        let expected = Markers {
            isolation: iso,
            cross_write,
        };
        markers.insert(configured.clone(), expected);

        let events: BTreeMap<String, Vec<Event>> = BTreeMap::new();
        let folded = Worlds::fold(&events, markers);
        prop_assert!(folded.is_ok());
        if let Ok(worlds) = folded {
            prop_assert_eq!(worlds.markers(&configured), expected);
            prop_assert_eq!(worlds.markers(&unknown), Markers::default());
            prop_assert!(worlds.projection(&configured).is_none());
            prop_assert!(worlds.projection(&unknown).is_none());
        }
    }

    #[test]
    fn fold_empty_event_lists_yields_empty_projections_and_zero_authority(
        world_names in prop::collection::btree_set("[a-z]{2,8}", 1..6),
        absent in "[0-9]{2,8}",
        actor_byte in any::<u8>(),
        scope in arb_role(),
    ) {
        let mut events: BTreeMap<String, Vec<Event>> = BTreeMap::new();
        let mut markers = BTreeMap::new();
        for w in &world_names {
            events.insert(w.clone(), Vec::new());
            markers.insert(
                w.clone(),
                Markers {
                    isolation: Isolation::Unisolated,
                    cross_write: true,
                },
            );
        }

        let folded = Worlds::fold(&events, markers);
        prop_assert!(folded.is_ok());
        if let Ok(worlds) = folded {
            let actor = make_key(actor_byte);
            for w in &world_names {
                prop_assert!(worlds.projection(w).is_some());
                prop_assert!(!worlds.holds_here(w, actor, scope));
                prop_assert!(!worlds.may_act(w, actor, scope));
                prop_assert!(worlds.authority(w, &[actor]).is_empty());
            }
            prop_assert!(worlds.projection(&absent).is_none());
        }
    }
}
