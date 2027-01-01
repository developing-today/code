//! Integration tests for `id_bevy_bridge::intent`.
//!
//! Verifies `Proposal` accessors, `Intent` shell-contract `input` frame
//! round-trips, `IntentDecodeError` guard cases, and monotonic `IntentOutbox`
//! queueing.

use id_bevy_bridge::intent::{Intent, IntentDecodeError, IntentOutbox, Proposal};
use serde_json::json;

#[test]
fn proposal_accessors_distinguish_upsert_and_retract() {
    let upsert = Proposal::Upsert {
        id: String::from("entity:avatar-1"),
        values: vec![(String::from("pos.x"), json!(4))],
    };
    assert_eq!(upsert.entity_id(), "entity:avatar-1");
    assert!(!upsert.is_retract());

    let retract = Proposal::Retract {
        id: String::from("entity:avatar-1"),
    };
    assert_eq!(retract.entity_id(), "entity:avatar-1");
    assert!(retract.is_retract());
}

#[test]
fn intent_input_frame_round_trips_upsert_and_retract() -> Result<(), IntentDecodeError> {
    let intent = Intent {
        intent_id: 7,
        based_on: Some(42),
        proposal: Proposal::Upsert {
            id: String::from("entity:lamp"),
            values: vec![(String::from("lit"), json!(true))],
        },
    };
    let frame = intent.to_input_frame();
    assert_eq!(frame.get("type"), Some(&json!("input")));
    let decoded = Intent::from_input_frame(&frame)?;
    assert_eq!(decoded, intent);

    let retract_intent = Intent {
        intent_id: 8,
        based_on: None,
        proposal: Proposal::Retract {
            id: String::from("entity:lamp"),
        },
    };
    let retract_frame = retract_intent.to_input_frame();
    let decoded_retract = Intent::from_input_frame(&retract_frame)?;
    assert_eq!(decoded_retract, retract_intent);
    Ok(())
}

#[test]
fn intent_from_input_frame_rejects_malformed_frames() {
    let wrong_type = json!({ "type": "join", "data_hex": "7b7d" });
    assert_eq!(
        Intent::from_input_frame(&wrong_type),
        Err(IntentDecodeError::NotInput)
    );

    let missing_hex = json!({ "type": "input" });
    assert_eq!(
        Intent::from_input_frame(&missing_hex),
        Err(IntentDecodeError::NotInput)
    );

    let odd_hex = json!({ "type": "input", "data_hex": "abc" });
    assert_eq!(
        Intent::from_input_frame(&odd_hex),
        Err(IntentDecodeError::BadHex)
    );

    let non_hex = json!({ "type": "input", "data_hex": "zz" });
    assert_eq!(
        Intent::from_input_frame(&non_hex),
        Err(IntentDecodeError::BadHex)
    );

    // Valid hex for "{}" (not a complete Intent JSON object).
    let bad_payload = json!({ "type": "input", "data_hex": "7b7d" });
    assert!(matches!(
        Intent::from_input_frame(&bad_payload),
        Err(IntentDecodeError::BadPayload(_))
    ));
}

#[test]
fn intent_outbox_assigns_monotonic_ids_and_preserves_order() {
    let mut outbox = IntentOutbox::default();
    assert!(outbox.is_empty());
    assert_eq!(outbox.len(), 0);

    let id1 = outbox.propose(
        Some(10),
        Proposal::Upsert {
            id: String::from("entity:a"),
            values: vec![],
        },
    );
    let id2 = outbox.propose(
        Some(11),
        Proposal::Retract {
            id: String::from("entity:b"),
        },
    );

    assert_eq!(id1, 1);
    assert_eq!(id2, 2);
    assert!(!outbox.is_empty());
    assert_eq!(outbox.len(), 2);
    assert_eq!(outbox.queued()[0].intent_id, 1);
    assert_eq!(outbox.queued()[0].based_on, Some(10));
    assert_eq!(outbox.queued()[1].intent_id, 2);
    assert_eq!(outbox.queued()[1].proposal.entity_id(), "entity:b");
}
