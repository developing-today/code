#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use bevy_ecs::world::World;
use id_bevy_bridge::map::{IdEntityMap, WorldName, WorldPosition};

#[test]
fn id_entity_map_tracks_entities_and_positions() {
    let mut world = World::new();
    let e1 = world
        .spawn((
            WorldName("hero".to_owned()),
            WorldPosition { x: 1.0, y: 2.0 },
        ))
        .id();
    let e2 = world.spawn(WorldName("npc".to_owned())).id();

    let mut map = IdEntityMap::new();
    assert!(map.is_empty());

    map.insert("id:hero", e1, 10);
    map.insert("id:npc", e2, 11);
    assert_eq!(map.len(), 2);
    assert!(map.contains("id:hero"));
    assert_eq!(map.entity("id:hero"), Some(e1));
    assert_eq!(map.position("id:hero"), Some(10));
    assert_eq!(map.iter().count(), 2);

    assert_eq!(map.remove("id:hero"), Some(e1));
    assert!(!map.contains("id:hero"));
    assert_eq!(map.len(), 1);
}
