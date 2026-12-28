//! Cross-platform Bevy bridge integration tests covering fail-closed schema
//! classification, atomic `apply_position` error rollback, replay oracle
//! divergence detection, and `LagBudget` / `JournalLag` accounting.
//!
//! Refs #13702, Refs #13704.

use bevy_ecs::prelude::World;
use id_bevy_bridge::projection::ProjectionError;
use id_bevy_bridge::{
    BridgeSchema, CanonicalState, ComponentRule, DataClass, Divergence, IdEntityMap, JournalDelta,
    JournalLag, LagBudget, LocalOnly, PositionBatch, PredicateRule, WorldName, WorldPosition,
    applied_position, apply_position, canonical_state, check_replay, compare, project_fixture,
    replay,
};
use serde_json::json;

fn core_schema() -> BridgeSchema {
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
        "ui.hover",
        PredicateRule {
            class: DataClass::Presentation,
            component: ComponentRule::Name,
        },
    );
    schema.register(
        "local.scratch",
        PredicateRule {
            class: DataClass::Local,
            component: ComponentRule::Name,
        },
    );
    schema
}

#[test]
fn apply_position_is_atomic_on_order_mismatch_and_invalid_value() -> Result<(), ProjectionError> {
    let schema = core_schema();
    assert!(DataClass::World.is_projected());
    assert!(!DataClass::Presentation.is_projected());
    assert!(!DataClass::Local.is_projected());
    assert_eq!(schema.world_predicates(), vec!["name", "position"]);

    let mut world = World::new();
    apply_position(
        &mut world,
        &schema,
        1,
        &[JournalDelta::Upsert {
            position: 1,
            id: "ent-alpha".to_owned(),
            values: vec![
                ("name".to_owned(), json!("Alpha")),
                ("position".to_owned(), json!([2.0, -3.5])),
                ("ui.hover".to_owned(), json!("ignored-presentation")),
                ("local.scratch".to_owned(), json!("ignored-local")),
                ("unregistered.field".to_owned(), json!("ignored-unknown")),
            ],
        }],
    )?;
    assert_eq!(applied_position(&world), Some(1));

    let err_order = apply_position(
        &mut world,
        &schema,
        1,
        &[JournalDelta::Upsert {
            position: 1,
            id: "ent-dup".to_owned(),
            values: vec![("name".to_owned(), json!("Dup"))],
        }],
    );
    assert_eq!(err_order, Err(ProjectionError::PositionOrder));
    assert!(err_order.err().is_some_and(|e| e.is_position_error()));

    let err_mismatch = apply_position(
        &mut world,
        &schema,
        2,
        &[JournalDelta::Upsert {
            position: 9,
            id: "ent-bad-pos".to_owned(),
            values: vec![("name".to_owned(), json!("BadPos"))],
        }],
    );
    assert_eq!(
        err_mismatch,
        Err(ProjectionError::PositionMismatch {
            expected: 2,
            found: 9,
        })
    );

    let err_invalid = apply_position(
        &mut world,
        &schema,
        2,
        &[
            JournalDelta::Upsert {
                position: 2,
                id: "ent-beta".to_owned(),
                values: vec![("name".to_owned(), json!("Beta"))],
            },
            JournalDelta::Upsert {
                position: 2,
                id: "ent-gamma".to_owned(),
                values: vec![("position".to_owned(), json!("not-a-pair"))],
            },
        ],
    );
    assert_eq!(
        err_invalid,
        Err(ProjectionError::InvalidValue("position".to_owned()))
    );
    assert_eq!(applied_position(&world), Some(1));
    let map = world.resource::<IdEntityMap>();
    assert_eq!(map.len(), 1);
    assert!(map.contains("ent-alpha"));
    assert!(!map.contains("ent-beta"));
    Ok(())
}

#[test]
fn replay_oracle_matches_live_projection_and_detects_divergences() -> Result<(), ProjectionError> {
    let schema = core_schema();
    let deltas = vec![
        JournalDelta::Upsert {
            position: 1,
            id: "hero".to_owned(),
            values: vec![
                ("name".to_owned(), json!("Ada")),
                ("position".to_owned(), json!([1.0, 2.0])),
            ],
        },
        JournalDelta::Upsert {
            position: 2,
            id: "companion".to_owned(),
            values: vec![("name".to_owned(), json!("Babbage"))],
        },
        JournalDelta::Retract {
            position: 3,
            id: "companion".to_owned(),
        },
    ];
    let batches: Vec<PositionBatch> = deltas
        .iter()
        .cloned()
        .map(|delta| PositionBatch {
            position: delta.position(),
            deltas: vec![delta],
        })
        .collect();

    let mut live = World::new();
    let final_pos = project_fixture(&mut live, &schema, &deltas)?;
    assert_eq!(final_pos, Some(3));

    // Local-only entities must never pollute canonical state or trigger Unmapped divergence.
    live.spawn((LocalOnly, WorldName("cursor".to_owned())));
    assert!(check_replay(&mut live, &schema, &batches).is_ok());

    let replayed = replay(&schema, &batches, Some(3))?;
    assert_eq!(replayed.entity_count(), 1);
    assert!(!replayed.has_unmapped_world_state());
    assert!(replayed.entity("hero").is_some_and(|e| e.is_complete()));

    let mut different_pos = replayed.clone();
    different_pos.applied = Some(2);
    let pos_div = compare(&different_pos, &replayed);
    assert!(matches!(pos_div, Err(Divergence::Applied { live: Some(2), replay: Some(3) })));
    assert_eq!(pos_div.err().map(|d| d.kind()), Some("applied"));

    live.spawn((
        WorldName("rogue".to_owned()),
        WorldPosition { x: 9.0, y: 9.0 },
    ));
    let unmapped_state: CanonicalState = canonical_state(&mut live);
    assert!(unmapped_state.has_unmapped_world_state());
    let unmapped_div = compare(&unmapped_state, &replayed);
    assert!(matches!(unmapped_div, Err(Divergence::Unmapped { live: 1, replay: 0 })));
    assert_eq!(unmapped_div.err().map(|d| d.kind()), Some("unmapped"));
    Ok(())
}

#[test]
fn lag_budget_and_journal_lag_catch_up_accounting() {
    assert_eq!(LagBudget::new(0).per_tick(), 1);
    let budget = LagBudget::new(4);
    assert_eq!(budget.per_tick(), 4);

    let caught_up = JournalLag {
        behind: 0,
        applied_last_tick: 2,
    };
    assert!(caught_up.caught_up());
    assert!(!caught_up.is_behind());
    assert!(caught_up.made_progress());
    assert_eq!(caught_up.ticks_to_catch_up(budget), 0);

    let behind = JournalLag {
        behind: 9,
        applied_last_tick: 4,
    };
    assert!(!behind.caught_up());
    assert!(behind.is_behind());
    assert_eq!(behind.ticks_to_catch_up(budget), 3);

    let empty_batch = PositionBatch {
        position: 5,
        deltas: Vec::new(),
    };
    assert!(empty_batch.is_empty());
    assert_eq!(empty_batch.len(), 0);
}
