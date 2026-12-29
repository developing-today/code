#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use bevy_ecs::world::World;
use id_bevy_bridge::fixture::JournalDelta;
use id_bevy_bridge::projection::{
    ProjectionError, applied_position, apply_position, mapped_entity,
};
use id_bevy_bridge::schema::{BridgeSchema, ComponentRule, DataClass, PredicateRule};
use serde_json::json;

#[test]
fn apply_position_projects_entities_and_enforces_position_invariants() {
    let mut schema = BridgeSchema::new();
    schema.register(
        "world:name",
        PredicateRule {
            class: DataClass::World,
            component: ComponentRule::Name,
        },
    );

    let mut world = World::new();
    assert_eq!(applied_position(&world), None);

    let d1 = vec![JournalDelta::Upsert {
        position: 1,
        id: "actor-1".to_owned(),
        values: vec![("world:name".to_owned(), json!("Runner"))],
    }];
    apply_position(&mut world, &schema, 1, &d1).unwrap();
    assert_eq!(applied_position(&world), Some(1));
    assert!(mapped_entity(&world, "actor-1").is_some());

    let mismatch = apply_position(&mut world, &schema, 2, &d1).unwrap_err();
    assert!(matches!(
        mismatch,
        ProjectionError::PositionMismatch {
            expected: 2,
            found: 1
        }
    ));

    let order = apply_position(&mut world, &schema, 1, &d1).unwrap_err();
    assert!(matches!(order, ProjectionError::PositionOrder));
}
