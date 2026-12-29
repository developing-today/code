//! Schema overwrite semantics, IdEntityMap re-insertion/position tracking, and
//! multi-entity projection parity tests for `id-bevy-bridge`
//! (Refs #5781, Refs #13702).

use bevy_ecs::world::World;
use id_bevy_bridge::map::{IdEntityMap, WorldName, WorldPosition};
use id_bevy_bridge::schema::{BridgeSchema, ComponentRule, DataClass, PredicateRule};

#[test]
fn bridge_schema_allows_rule_reclassification_and_preserves_siblings() {
    let mut schema = BridgeSchema::new();
    let world_name = PredicateRule {
        class: DataClass::World,
        component: ComponentRule::Name,
    };
    let pres_name = PredicateRule {
        class: DataClass::Presentation,
        component: ComponentRule::Name,
    };
    let world_pos = PredicateRule {
        class: DataClass::World,
        component: ComponentRule::Position2,
    };

    schema.register("super:label", world_name);
    schema.register("super:pos", world_pos);
    assert_eq!(schema.rule("super:label"), Some(world_name));
    assert_eq!(schema.rule("super:pos"), Some(world_pos));

    // Re-registering updates the predicate in place without disturbing siblings.
    schema.register("super:label", pres_name);
    assert_eq!(schema.rule("super:label"), Some(pres_name));
    assert_eq!(schema.rule("super:pos"), Some(world_pos));
}

#[test]
fn id_entity_map_updates_position_on_reinsert_and_handles_bulk_removal() {
    let mut world = World::new();
    let mut map = IdEntityMap::new();

    let mut entities = Vec::new();
    for idx in 0..8_u64 {
        let entity = world
            .spawn((
                WorldName(format!("node-{idx}")),
                WorldPosition {
                    x: idx as f64,
                    y: -(idx as f64),
                },
            ))
            .id();
        map.insert(&format!("id:node-{idx}"), entity, idx * 10);
        entities.push(entity);
    }

    assert_eq!(map.len(), 8);
    assert_eq!(map.position("id:node-3"), Some(30));

    // Re-inserting an existing key updates its journal position without growing len.
    map.insert("id:node-3", entities[3], 999);
    assert_eq!(map.len(), 8);
    assert_eq!(map.position("id:node-3"), Some(999));

    for idx in 0..8_u64 {
        let removed = map.remove(&format!("id:node-{idx}"));
        assert_eq!(removed, Some(entities[idx as usize]));
    }
    assert!(map.is_empty());
}
