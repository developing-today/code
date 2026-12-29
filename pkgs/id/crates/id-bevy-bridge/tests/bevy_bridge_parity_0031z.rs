//! Additive Bevy bridge intent framing, monotonic outbox, and sequential ECS
//! journal projection parity tests for `id-bevy-bridge` (Refs #5781,
//! Refs #13702).

use bevy_ecs::world::World;
use id_bevy_bridge::fixture::JournalDelta;
use id_bevy_bridge::intent::{Intent, IntentDecodeError, IntentOutbox, Proposal};
use id_bevy_bridge::projection::{
    ProjectionError, applied_position, apply_position, mapped_entity,
};
use id_bevy_bridge::schema::{BridgeSchema, ComponentRule, DataClass, PredicateRule};
use serde_json::json;

#[test]
fn intent_frame_roundtrip_and_outbox_monotonicity() -> Result<(), String> {
    let intent = Intent {
        intent_id: 19,
        based_on: Some(11),
        proposal: Proposal::Upsert {
            id: "entity-super-1".to_owned(),
            values: vec![("world:name".to_owned(), json!("Beacon"))],
        },
    };
    let wire_frame = intent.to_input_frame();
    let decoded = Intent::from_input_frame(&wire_frame)
        .map_err(|e| format!("Intent::from_input_frame failed: {e:?}"))?;
    if decoded != intent {
        return Err(format!(
            "intent roundtrip mismatch: {decoded:?} != {intent:?}"
        ));
    }

    match Intent::from_input_frame(&json!({"type": "view"})) {
        Err(IntentDecodeError::NotInput) => {}
        other => {
            return Err(format!(
                "non-input frame did not return NotInput: {other:?}"
            ));
        }
    }

    let mut outbox = IntentOutbox::default();
    let id1 = outbox.propose(
        None,
        Proposal::Retract {
            id: "e-1".to_owned(),
        },
    );
    let id2 = outbox.propose(
        Some(1),
        Proposal::Retract {
            id: "e-2".to_owned(),
        },
    );
    let id3 = outbox.propose(
        Some(2),
        Proposal::Retract {
            id: "e-3".to_owned(),
        },
    );
    if !(id1 < id2 && id2 < id3) || outbox.queued().len() != 3 {
        return Err("IntentOutbox failed monotonic ID or queue length invariant".to_owned());
    }
    Ok(())
}

#[test]
fn sequential_projection_advances_position_and_rejects_mismatch_or_replay() -> Result<(), String> {
    let mut schema = BridgeSchema::new();
    schema.register(
        "world:name",
        PredicateRule {
            class: DataClass::World,
            component: ComponentRule::Name,
        },
    );

    let mut world = World::new();
    if applied_position(&world).is_some() {
        return Err("fresh Bevy world should have no applied journal position".to_owned());
    }

    let pos1 = vec![JournalDelta::Upsert {
        position: 1,
        id: "hero-1".to_owned(),
        values: vec![("world:name".to_owned(), json!("Scout"))],
    }];
    apply_position(&mut world, &schema, 1, &pos1)
        .map_err(|e| format!("apply_position(1) failed: {e:?}"))?;
    if applied_position(&world) != Some(1) || mapped_entity(&world, "hero-1").is_none() {
        return Err("position 1 projection did not register hero-1".to_owned());
    }

    let pos2 = vec![JournalDelta::Upsert {
        position: 2,
        id: "hero-2".to_owned(),
        values: vec![("world:name".to_owned(), json!("Pilot"))],
    }];
    apply_position(&mut world, &schema, 2, &pos2)
        .map_err(|e| format!("apply_position(2) failed: {e:?}"))?;
    if applied_position(&world) != Some(2) || mapped_entity(&world, "hero-2").is_none() {
        return Err("position 2 projection did not register hero-2".to_owned());
    }

    match apply_position(&mut world, &schema, 3, &pos1) {
        Err(ProjectionError::PositionMismatch {
            expected: 3,
            found: 1,
        }) => {}
        other => {
            return Err(format!("expected PositionMismatch(3, 1), got {other:?}"));
        }
    }

    match apply_position(&mut world, &schema, 2, &pos2) {
        Err(ProjectionError::PositionOrder) => {}
        other => return Err(format!("expected PositionOrder on replay, got {other:?}")),
    }
    Ok(())
}
