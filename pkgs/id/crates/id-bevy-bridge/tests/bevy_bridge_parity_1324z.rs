//! Schema predicate registration, DataClass/ComponentRule classification, and
//! IdEntityMap lifecycle parity tests for `id-bevy-bridge` (Refs #5781,
//! Refs #13702).

use bevy_ecs::world::World;
use id_bevy_bridge::map::{IdEntityMap, WorldName, WorldPosition};
use id_bevy_bridge::schema::{BridgeSchema, ComponentRule, DataClass, PredicateRule};

#[test]
fn bridge_schema_distinguishes_world_and_presentation_predicates() {
    let mut schema = BridgeSchema::new();
    assert!(schema.rule("world:title").is_none());

    let name_rule = PredicateRule {
        class: DataClass::World,
        component: ComponentRule::Name,
    };
    let pos_rule = PredicateRule {
        class: DataClass::Presentation,
        component: ComponentRule::Position2,
    };

    schema.register("world:title", name_rule);
    schema.register("world:pos2", pos_rule);

    assert_eq!(schema.rule("world:title"), Some(name_rule));
    assert_eq!(schema.rule("world:pos2"), Some(pos_rule));
    assert_eq!(schema.rule("world:unregistered"), None);
}

#[test]
fn id_entity_map_updates_tracks_positions_and_removes_entities_cleanly() {
    let mut world = World::new();
    let e_player = world
        .spawn((
            WorldName("player-1".to_owned()),
            WorldPosition { x: 4.0, y: -3.0 },
        ))
        .id();
    let e_marker = world
        .spawn((
            WorldName("waypoint".to_owned()),
            WorldPosition { x: 0.0, y: 0.0 },
        ))
        .id();

    let mut map = IdEntityMap::new();
    assert!(map.is_empty());
    assert_eq!(map.len(), 0);

    map.insert("id:player-1", e_player, 100);
    map.insert("id:waypoint", e_marker, 101);
    assert_eq!(map.len(), 2);
    assert!(map.contains("id:player-1"));
    assert_eq!(map.entity("id:player-1"), Some(e_player));
    assert_eq!(map.position("id:player-1"), Some(100));
    assert_eq!(map.position("id:waypoint"), Some(101));
    assert_eq!(map.iter().count(), 2);

    assert_eq!(map.remove("id:player-1"), Some(e_player));
    assert_eq!(map.remove("id:player-1"), None);
    assert!(!map.contains("id:player-1"));
    assert_eq!(map.len(), 1);
    assert_eq!(map.entity("id:waypoint"), Some(e_marker));
}
