//! Integration tests for `id-bevy-bridge` fail-closed schema classification
//! and shell-contract intent wire encoding (`Refs #5781`, `Refs #13702`,
//! `Refs #13703`, `Refs #13704`).

use std::error::Error;

use id_bevy_bridge::intent::{Intent, IntentDecodeError, Proposal};
use id_bevy_bridge::schema::{BridgeSchema, ComponentRule, DataClass, PredicateRule};
use serde_json::json;

#[test]
fn bridge_schema_fails_closed_and_sorts_world_predicates() {
    assert!(DataClass::World.is_projected());
    assert!(!DataClass::Presentation.is_projected());
    assert!(!DataClass::Local.is_projected());

    let mut schema = BridgeSchema::new();
    assert!(schema.is_empty());
    assert_eq!(schema.len(), 0);
    assert_eq!(schema.rule("unclassified"), None);
    assert!(!schema.contains("unclassified"));
    assert!(!schema.is_world_predicate("unclassified"));

    schema.register(
        "world.pos",
        PredicateRule {
            class: DataClass::World,
            component: ComponentRule::Position2,
        },
    );
    schema.register(
        "world.name",
        PredicateRule {
            class: DataClass::World,
            component: ComponentRule::Name,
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
        "local.cache",
        PredicateRule {
            class: DataClass::Local,
            component: ComponentRule::Position2,
        },
    );

    assert!(!schema.is_empty());
    assert_eq!(schema.len(), 4);
    assert!(schema.contains("ui.hover"));
    assert!(!schema.is_world_predicate("ui.hover"));
    assert!(!schema.is_world_predicate("local.cache"));
    assert!(schema.is_world_predicate("world.pos"));
    assert_eq!(schema.world_predicates(), vec!["world.name", "world.pos"]);
}

#[test]
fn intent_input_frame_roundtrip_and_decode_error_boundaries() -> Result<(), Box<dyn Error>> {
    let upsert = Intent {
        intent_id: 42,
        based_on: Some(7),
        proposal: Proposal::Upsert {
            id: String::from("ent-1"),
            values: vec![
                (String::from("world.name"), json!("beacon")),
                (String::from("world.pos"), json!([12, -4])),
            ],
        },
    };
    assert_eq!(upsert.proposal.entity_id(), "ent-1");
    assert!(!upsert.proposal.is_retract());

    let encoded_upsert = upsert.to_input_frame();
    assert_eq!(encoded_upsert["type"], "input");
    assert_eq!(Intent::from_input_frame(&encoded_upsert)?, upsert);

    let retract = Intent {
        intent_id: 43,
        based_on: None,
        proposal: Proposal::Retract {
            id: String::from("ent-1"),
        },
    };
    assert_eq!(retract.proposal.entity_id(), "ent-1");
    assert!(retract.proposal.is_retract());
    let encoded_retract = retract.to_input_frame();
    assert_eq!(Intent::from_input_frame(&encoded_retract)?, retract);

    // Wrong frame type or missing data_hex -> NotInput.
    assert_eq!(
        Intent::from_input_frame(&json!({"type": "view", "data_hex": ""})),
        Err(IntentDecodeError::NotInput)
    );
    assert_eq!(
        Intent::from_input_frame(&json!({"type": "input"})),
        Err(IntentDecodeError::NotInput)
    );

    // Odd-length or non-hex data_hex -> BadHex.
    assert_eq!(
        Intent::from_input_frame(&json!({"type": "input", "data_hex": "abc"})),
        Err(IntentDecodeError::BadHex)
    );
    assert_eq!(
        Intent::from_input_frame(&json!({"type": "input", "data_hex": "zzzz"})),
        Err(IntentDecodeError::BadHex)
    );

    // Valid hex of non-Intent JSON -> BadPayload.
    // "{}" in hex is "7b7d".
    assert!(matches!(
        Intent::from_input_frame(&json!({"type": "input", "data_hex": "7b7d"})),
        Err(IntentDecodeError::BadPayload(_))
    ));
    Ok(())
}
