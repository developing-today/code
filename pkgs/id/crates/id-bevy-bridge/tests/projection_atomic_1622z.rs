//! Integration tests for atomic journal projection, entity retraction,
//! and fixture ordering invariants in `id-bevy-bridge` (#12818).

use bevy_ecs::world::World;
use id_bevy_bridge::fixture::JournalDelta;
use id_bevy_bridge::map::{WorldName, WorldPosition};
use id_bevy_bridge::projection::{
    ProjectionError, applied_position, apply_position, mapped_entity, project_fixture,
};
use id_bevy_bridge::schema::{BridgeSchema, ComponentRule, DataClass, PredicateRule};
use serde_json::json;

fn test_schema() -> BridgeSchema {
    let mut schema = BridgeSchema::new();
    schema.register(
        "world:name",
        PredicateRule {
            class: DataClass::World,
            component: ComponentRule::Name,
        },
    );
    schema.register(
        "world:pos",
        PredicateRule {
            class: DataClass::World,
            component: ComponentRule::Position2,
        },
    );
    schema.register(
        "ui:label",
        PredicateRule {
            class: DataClass::Presentation,
            component: ComponentRule::Name,
        },
    );
    schema
}

#[test]
fn invalid_delta_in_batch_leaves_world_and_position_unchanged() -> Result<(), String> {
    let schema = test_schema();
    let mut world = World::new();

    // Position 1 has a valid first delta and an invalid Position2 second delta.
    let bad_batch = vec![
        JournalDelta::Upsert {
            position: 1,
            id: "hero-1".to_owned(),
            values: vec![("world:name".to_owned(), json!("Scout"))],
        },
        JournalDelta::Upsert {
            position: 1,
            id: "hero-2".to_owned(),
            values: vec![("world:pos".to_owned(), json!(["not-a-number", 2.0]))],
        },
    ];
    let err = apply_position(&mut world, &schema, 1, &bad_batch);
    assert_eq!(
        err,
        Err(ProjectionError::InvalidValue("world:pos".to_owned()))
    );
    assert!(matches!(err, Err(ref e) if !e.is_position_error()));

    // Atomicity: neither hero-1 nor AppliedPosition may be mutated.
    assert_eq!(applied_position(&world), None);
    assert!(mapped_entity(&world, "hero-1").is_none());
    assert!(mapped_entity(&world, "hero-2").is_none());
    Ok(())
}

#[test]
fn project_fixture_applies_world_components_ignores_presentation_and_retracts() -> Result<(), String>
{
    let schema = test_schema();
    let mut world = World::new();

    // Empty fixture returns Ok(None).
    assert_eq!(project_fixture(&mut world, &schema, &[]), Ok(None));

    // Out-of-order fixture is rejected before anything applies.
    let unsorted = vec![
        JournalDelta::Upsert {
            position: 3,
            id: "e1".to_owned(),
            values: vec![("world:name".to_owned(), json!("Late"))],
        },
        JournalDelta::Upsert {
            position: 2,
            id: "e2".to_owned(),
            values: vec![("world:name".to_owned(), json!("Early"))],
        },
    ];
    assert_eq!(
        project_fixture(&mut world, &schema, &unsorted),
        Err(ProjectionError::PositionOrder)
    );
    assert_eq!(applied_position(&world), None);

    // Valid ordered fixture: upsert World components (ignoring Presentation), then retract.
    let ordered = vec![
        JournalDelta::Upsert {
            position: 1,
            id: "ship-1".to_owned(),
            values: vec![
                ("world:name".to_owned(), json!("Kestrel")),
                ("world:pos".to_owned(), json!([10.5, -4.25])),
                ("ui:label".to_owned(), json!("IgnoredPresentation")),
            ],
        },
        JournalDelta::Upsert {
            position: 2,
            id: "ship-2".to_owned(),
            values: vec![("world:name".to_owned(), json!("Vanguard"))],
        },
        JournalDelta::Retract {
            position: 3,
            id: "ship-2".to_owned(),
        },
    ];
    assert_eq!(project_fixture(&mut world, &schema, &ordered), Ok(Some(3)));
    assert_eq!(applied_position(&world), Some(3));
    assert!(mapped_entity(&world, "ship-2").is_none());

    let ship1 =
        mapped_entity(&world, "ship-1").ok_or_else(|| "ship-1 should remain mapped".to_owned())?;
    assert_eq!(
        world.get::<WorldName>(ship1),
        Some(&WorldName("Kestrel".to_owned()))
    );
    assert_eq!(
        world.get::<WorldPosition>(ship1),
        Some(&WorldPosition { x: 10.5, y: -4.25 })
    );
    Ok(())
}
