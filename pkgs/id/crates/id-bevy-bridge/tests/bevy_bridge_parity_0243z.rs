//! Intent codec, presentation-class prediction override, and per-tick lag
//! budget catch-up parity tests for `id-bevy-bridge`
//! (Refs #5781, #13702, #13703).

use std::sync::Arc;

use bevy_ecs::world::World;
use id_bevy_bridge::fixture::{HostedWorldFixture, JournalDelta};
use id_bevy_bridge::intent::{
    Intent, IntentDecodeError, IntentOutbox, PredictedPosition, Proposal, presented_position,
};
use id_bevy_bridge::map::WorldPosition;
use id_bevy_bridge::projection::applied_position;
use id_bevy_bridge::schema::{BridgeSchema, ComponentRule, DataClass, PredicateRule};
use id_bevy_bridge::tail::{JournalLag, JournalTail, LagBudget, tail_journal};
use serde_json::json;

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn intent_codec_roundtrips_upsert_and_retract_and_rejects_malformed_frames() -> TestResult {
    let upsert = Intent {
        intent_id: 11,
        based_on: Some(5),
        proposal: Proposal::Upsert {
            id: "actor-1".to_owned(),
            values: vec![("world:pos".to_owned(), json!([1.5, -2.5]))],
        },
    };
    assert_eq!(upsert.proposal.entity_id(), "actor-1");
    assert!(!upsert.proposal.is_retract());
    let encoded_upsert = upsert.to_input_frame();
    assert_eq!(Intent::from_input_frame(&encoded_upsert)?, upsert);

    let retract = Intent {
        intent_id: 12,
        based_on: None,
        proposal: Proposal::Retract {
            id: "actor-1".to_owned(),
        },
    };
    assert_eq!(retract.proposal.entity_id(), "actor-1");
    assert!(retract.proposal.is_retract());
    let encoded_retract = retract.to_input_frame();
    assert_eq!(Intent::from_input_frame(&encoded_retract)?, retract);

    assert_eq!(
        Intent::from_input_frame(&json!({"type": "chat", "text": "hi"})),
        Err(IntentDecodeError::NotInput)
    );
    assert_eq!(
        Intent::from_input_frame(&json!({"type": "input", "data_hex": "xyz"})),
        Err(IntentDecodeError::BadHex)
    );
    assert!(matches!(
        Intent::from_input_frame(&json!({"type": "input", "data_hex": "7b7d"})),
        Err(IntentDecodeError::BadPayload(_))
    ));
    Ok(())
}

#[test]
fn presented_position_prefers_prediction_and_falls_back_to_applied_world_position() {
    let mut world = World::new();
    let applied = WorldPosition { x: 10.0, y: 20.0 };
    let predicted = WorldPosition { x: 12.5, y: 19.0 };

    let entity = world.spawn(applied).id();
    assert_eq!(presented_position(&world, entity), Some((applied, false)));

    world.entity_mut(entity).insert(PredictedPosition {
        intent_id: 42,
        at: predicted,
    });
    assert_eq!(presented_position(&world, entity), Some((predicted, true)));

    world.entity_mut(entity).remove::<PredictedPosition>();
    assert_eq!(presented_position(&world, entity), Some((applied, false)));

    let bare_entity = world.spawn_empty().id();
    assert_eq!(presented_position(&world, bare_entity), None);
}

#[test]
fn intent_outbox_and_journal_tail_catch_up_respect_lag_budget() {
    let mut outbox = IntentOutbox::default();
    assert!(outbox.is_empty());
    let id1 = outbox.propose(
        None,
        Proposal::Retract {
            id: "e1".to_owned(),
        },
    );
    let id2 = outbox.propose(
        Some(1),
        Proposal::Retract {
            id: "e2".to_owned(),
        },
    );
    let id3 = outbox.propose(
        Some(2),
        Proposal::Retract {
            id: "e3".to_owned(),
        },
    );
    assert_eq!(outbox.len(), 3);
    assert!(id1 < id2 && id2 < id3);

    let fixture = Arc::new(HostedWorldFixture::new());
    for pos in 1_u64..=3 {
        fixture.append(vec![JournalDelta::Upsert {
            position: pos,
            id: format!("node-{pos}"),
            values: vec![("world:name".to_owned(), json!(format!("Node {pos}")))],
        }]);
    }

    let mut schema = BridgeSchema::new();
    schema.register(
        "world:name",
        PredicateRule {
            class: DataClass::World,
            component: ComponentRule::Name,
        },
    );

    let mut world = World::new();
    world.insert_resource(JournalTail::new(fixture, schema, LagBudget::new(2)));

    // First tick applies 2 of 3 pending positions.
    tail_journal(&mut world);
    assert_eq!(applied_position(&world), Some(2));
    let lag_tick1 = *world.resource::<JournalLag>();
    assert_eq!(lag_tick1.applied_last_tick, 2);
    assert!(!lag_tick1.caught_up());

    // Second tick drains the remaining 1 position and marks caught_up.
    tail_journal(&mut world);
    assert_eq!(applied_position(&world), Some(3));
    let lag_tick2 = *world.resource::<JournalLag>();
    assert_eq!(lag_tick2.applied_last_tick, 1);
    assert!(lag_tick2.caught_up());
}
