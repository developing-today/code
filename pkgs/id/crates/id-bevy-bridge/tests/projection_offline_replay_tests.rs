//! Offline-replay verification tests for [`id_bevy_bridge::projection`]
//! (Refs #13702, Refs #13704, Refs #5781).
//!
//! Covers defensive journal-replay invariants for [`apply_position`],
//! [`project_fixture`], [`AppliedPosition`], [`ProjectionError`], and
//! [`mapped_entity`]: strict position monotonicity, batch position-mismatch
//! rejection, all-or-nothing batch atomicity on malformed predicate values,
//! fail-closed `Presentation`/`Local`/unclassified predicate filtering, and
//! idempotent retraction/re-projection lifecycles.

use std::error::Error;

use bevy_ecs::prelude::World;
use id_bevy_bridge::projection::{
    AppliedPosition, ProjectionError, applied_position, apply_position, mapped_entity,
    project_fixture,
};
use id_bevy_bridge::{
    BridgeSchema, ComponentRule, DataClass, IdEntityMap, JournalDelta, PredicateRule, WorldName,
    WorldPosition,
};
use serde_json::json;

type TestResult = Result<(), Box<dyn Error>>;

fn world_schema() -> BridgeSchema {
    let mut schema = BridgeSchema::new();
    schema.register(
        "name",
        PredicateRule {
            class: DataClass::World,
            component: ComponentRule::Name,
        },
    );
    schema.register(
        "position",
        PredicateRule {
            class: DataClass::World,
            component: ComponentRule::Position2,
        },
    );
    schema.register(
        "ui.hover_label",
        PredicateRule {
            class: DataClass::Presentation,
            component: ComponentRule::Name,
        },
    );
    schema.register(
        "local.debug_pos",
        PredicateRule {
            class: DataClass::Local,
            component: ComponentRule::Position2,
        },
    );
    schema
}

#[test]
fn offline_replay_rejects_duplicate_and_regressing_journal_positions() -> TestResult {
    let schema = world_schema();
    let mut world = World::new();
    assert_eq!(applied_position(&world), None);

    let initial = JournalDelta::Upsert {
        position: 5,
        id: "entity-ada".to_owned(),
        values: vec![("name".to_owned(), json!("Ada"))],
    };
    apply_position(&mut world, &schema, 5, &[initial])?;
    assert_eq!(applied_position(&world), Some(5));

    let Some(watermark) = world.get_resource::<AppliedPosition>().copied() else {
        return Err("AppliedPosition resource missing after apply_position".into());
    };
    assert!(!watermark.is_empty());
    assert!(watermark.is_applied(4));
    assert!(watermark.is_applied(5));
    assert!(!watermark.is_applied(6));

    for bad_pos in [5_u64, 4_u64, 0_u64] {
        let replay = JournalDelta::Upsert {
            position: bad_pos,
            id: "entity-ada".to_owned(),
            values: vec![("name".to_owned(), json!("Tampered"))],
        };
        let err = apply_position(&mut world, &schema, bad_pos, &[replay])
            .err()
            .ok_or("expected PositionOrder rejection")?;
        assert_eq!(err, ProjectionError::PositionOrder);
        assert!(err.is_position_error());
    }

    let entity = mapped_entity(&world, "entity-ada").ok_or("entity-ada must remain mapped")?;
    let name = world
        .entity(entity)
        .get::<WorldName>()
        .ok_or("WorldName missing")?;
    assert_eq!(name.0, "Ada");
    assert_eq!(applied_position(&world), Some(5));
    Ok(())
}

#[test]
fn offline_replay_rejects_mismatched_delta_position_within_batch_atomically() -> TestResult {
    let schema = world_schema();
    let mut world = World::new();

    let batch = [
        JournalDelta::Upsert {
            position: 2,
            id: "entity-first".to_owned(),
            values: vec![("name".to_owned(), json!("First"))],
        },
        JournalDelta::Upsert {
            position: 3,
            id: "entity-second".to_owned(),
            values: vec![("name".to_owned(), json!("Second"))],
        },
    ];

    let err = apply_position(&mut world, &schema, 2, &batch)
        .err()
        .ok_or("expected PositionMismatch error")?;
    assert_eq!(
        err,
        ProjectionError::PositionMismatch {
            expected: 2,
            found: 3,
        }
    );
    assert!(err.is_position_error());
    assert_eq!(applied_position(&world), None);
    assert_eq!(mapped_entity(&world, "entity-first"), None);
    assert_eq!(mapped_entity(&world, "entity-second"), None);
    Ok(())
}

#[test]
fn offline_replay_preserves_batch_atomicity_on_invalid_predicate_values() -> TestResult {
    let schema = world_schema();
    let mut world = World::new();

    let malformed_cases = [
        ("name", json!(42)),
        ("position", json!([1.0])),
        ("position", json!([1.0, 2.0, 3.0])),
        ("position", json!(["1.0", 2.0])),
        ("position", json!({"x": 1.0, "y": 2.0})),
    ];

    for (pred, bad_val) in malformed_cases {
        let batch = [
            JournalDelta::Upsert {
                position: 1,
                id: "entity-valid".to_owned(),
                values: vec![("name".to_owned(), json!("ShouldRollback"))],
            },
            JournalDelta::Upsert {
                position: 1,
                id: "entity-bad".to_owned(),
                values: vec![(pred.to_owned(), bad_val)],
            },
        ];
        let err = apply_position(&mut world, &schema, 1, &batch)
            .err()
            .ok_or("expected InvalidValue error")?;
        assert_eq!(err, ProjectionError::InvalidValue(pred.to_owned()));
        assert!(!err.is_position_error());
        assert_eq!(applied_position(&world), None);
        assert_eq!(mapped_entity(&world, "entity-valid"), None);
        assert_eq!(mapped_entity(&world, "entity-bad"), None);
    }
    Ok(())
}

#[test]
fn offline_replay_rejects_non_monotonic_fixture_before_applying_any_delta() -> TestResult {
    let schema = world_schema();

    for bad_fixture in [
        vec![
            JournalDelta::Upsert {
                position: 1,
                id: "a".to_owned(),
                values: vec![("name".to_owned(), json!("A"))],
            },
            JournalDelta::Upsert {
                position: 1,
                id: "b".to_owned(),
                values: vec![("name".to_owned(), json!("B"))],
            },
        ],
        vec![
            JournalDelta::Upsert {
                position: 3,
                id: "a".to_owned(),
                values: vec![("name".to_owned(), json!("A"))],
            },
            JournalDelta::Upsert {
                position: 2,
                id: "b".to_owned(),
                values: vec![("name".to_owned(), json!("B"))],
            },
        ],
    ] {
        let mut world = World::new();
        let err = project_fixture(&mut world, &schema, &bad_fixture)
            .err()
            .ok_or("expected PositionOrder error on non-monotonic fixture")?;
        assert_eq!(err, ProjectionError::PositionOrder);
        assert_eq!(applied_position(&world), None);
        assert_eq!(mapped_entity(&world, "a"), None);
        assert_eq!(mapped_entity(&world, "b"), None);
    }
    Ok(())
}

#[test]
fn offline_replay_ignores_presentation_local_and_unclassified_predicates() -> TestResult {
    let schema = world_schema();
    let mut world = World::new();

    let delta = JournalDelta::Upsert {
        position: 1,
        id: "entity-filtered".to_owned(),
        values: vec![
            ("name".to_owned(), json!("Visible")),
            ("position".to_owned(), json!([3.5, -4.25])),
            ("ui.hover_label".to_owned(), json!(999)),
            ("local.debug_pos".to_owned(), json!("not-an-array")),
            ("unregistered.extension".to_owned(), json!({"any": true})),
        ],
    };

    let final_pos = project_fixture(&mut world, &schema, &[delta])?;
    assert_eq!(final_pos, Some(1));

    let entity = mapped_entity(&world, "entity-filtered").ok_or("entity should be mapped")?;
    let entity_ref = world.entity(entity);
    assert_eq!(
        entity_ref.get::<WorldName>(),
        Some(&WorldName("Visible".to_owned()))
    );
    assert_eq!(
        entity_ref.get::<WorldPosition>(),
        Some(&WorldPosition { x: 3.5, y: -4.25 })
    );
    Ok(())
}

#[test]
fn offline_replay_retract_despawns_idempotently_and_allows_clean_reprojection() -> TestResult {
    let schema = world_schema();
    let mut world = World::new();

    // Retracting a missing entity is an idempotent no-op that still advances the watermark.
    apply_position(
        &mut world,
        &schema,
        1,
        &[JournalDelta::Retract {
            position: 1,
            id: "entity-ghost".to_owned(),
        }],
    )?;
    assert_eq!(applied_position(&world), Some(1));

    apply_position(
        &mut world,
        &schema,
        2,
        &[JournalDelta::Upsert {
            position: 2,
            id: "entity-a".to_owned(),
            values: vec![("name".to_owned(), json!("FirstLife"))],
        }],
    )?;
    let first_entity = mapped_entity(&world, "entity-a").ok_or("entity-a should exist at pos 2")?;

    apply_position(
        &mut world,
        &schema,
        3,
        &[JournalDelta::Retract {
            position: 3,
            id: "entity-a".to_owned(),
        }],
    )?;
    assert_eq!(mapped_entity(&world, "entity-a"), None);

    // Second retraction of the same entity stays idempotent.
    apply_position(
        &mut world,
        &schema,
        4,
        &[JournalDelta::Retract {
            position: 4,
            id: "entity-a".to_owned(),
        }],
    )?;
    assert_eq!(mapped_entity(&world, "entity-a"), None);

    // Re-projecting allocates a clean mapping at position 5.
    apply_position(
        &mut world,
        &schema,
        5,
        &[JournalDelta::Upsert {
            position: 5,
            id: "entity-a".to_owned(),
            values: vec![("name".to_owned(), json!("SecondLife"))],
        }],
    )?;
    let second_entity =
        mapped_entity(&world, "entity-a").ok_or("entity-a should exist at pos 5")?;
    assert_ne!(first_entity, second_entity);
    let map = world
        .get_resource::<IdEntityMap>()
        .ok_or("IdEntityMap missing")?;
    assert_eq!(map.position("entity-a"), Some(5));
    let name = world
        .entity(second_entity)
        .get::<WorldName>()
        .ok_or("WorldName missing on re-projected entity")?;
    assert_eq!(name.0, "SecondLife");
    Ok(())
}
