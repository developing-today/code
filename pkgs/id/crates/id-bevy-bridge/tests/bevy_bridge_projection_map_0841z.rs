//! Integration contract tests for `id-bevy-bridge` entity mapping and
//! projection position tracking (`Refs #13702`, `Refs #13703`, `Refs #13704`).

use bevy_ecs::world::World;
use id_bevy_bridge::map::{IdEntityMap, LocalOnly, WorldName, WorldPosition};
use id_bevy_bridge::projection::{
    AppliedPosition, ProjectionError, applied_position, mapped_entity,
};

#[test]
fn entity_map_tracks_insert_lookup_reverse_lookup_remove_and_clear() {
    let mut world = World::new();
    let e1 = world
        .spawn((
            WorldName(String::from("hero")),
            WorldPosition { x: 1.5, y: -2.0 },
        ))
        .id();
    let e2 = world
        .spawn((LocalOnly, WorldPosition { x: 0.0, y: 4.0 }))
        .id();

    let mut map = IdEntityMap::new();
    assert!(map.is_empty());
    assert_eq!(map.len(), 0);
    assert_eq!(map.max_position(), None);

    map.insert("doc:hero", e1, 10);
    map.insert("doc:prop", e2, 25);

    assert!(!map.is_empty());
    assert_eq!(map.len(), 2);
    assert!(map.contains("doc:hero"));
    assert!(map.contains_entity(e1));
    assert_eq!(map.entity("doc:hero"), Some(e1));
    assert_eq!(map.position("doc:hero"), Some(10));
    assert_eq!(map.id_for_entity(e2), Some("doc:prop"));
    assert_eq!(map.max_position(), Some(25));
    assert_eq!(map.iter().count(), 2);

    assert_eq!(map.remove("doc:prop"), Some(e2));
    assert!(!map.contains("doc:prop"));
    assert!(!map.contains_entity(e2));
    assert_eq!(map.max_position(), Some(10));

    map.clear();
    assert!(map.is_empty());
    assert_eq!(map.max_position(), None);
}

#[test]
fn applied_position_and_world_helpers_reflect_empty_and_inserted_resources() {
    let empty_pos = AppliedPosition::default();
    assert_eq!(empty_pos.get(), None);
    assert!(empty_pos.is_empty());
    assert!(!empty_pos.is_applied(0));
    assert!(!empty_pos.is_applied(1));

    let mut world = World::new();
    assert_eq!(applied_position(&world), None);
    assert_eq!(mapped_entity(&world, "doc:missing"), None);

    let e1 = world.spawn_empty().id();
    let mut map = IdEntityMap::new();
    map.insert("doc:actor", e1, 42);
    world.insert_resource(map);
    world.insert_resource(AppliedPosition::default());

    assert_eq!(applied_position(&world), None);
    assert_eq!(mapped_entity(&world, "doc:actor"), Some(e1));
    assert_eq!(mapped_entity(&world, "doc:missing"), None);
}

#[test]
fn projection_error_position_classification_matches_variants() {
    let order = ProjectionError::PositionOrder;
    assert!(order.is_position_error());

    let mismatch = ProjectionError::PositionMismatch {
        expected: 7,
        found: 9,
    };
    assert!(mismatch.is_position_error());

    let invalid = ProjectionError::InvalidValue(String::from("bad coordinate payload"));
    assert!(!invalid.is_position_error());
}
