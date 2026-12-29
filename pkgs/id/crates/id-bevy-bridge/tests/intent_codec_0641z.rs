//! Integration tests for `id-bevy-bridge` intent framing, outbox, and outcome contracts.
//!
//! Verifies shell-contract `input` frame encoding/decoding (`Intent::to_input_frame`,
//! `Intent::from_input_frame`), `IntentDecodeError` failure modes, `Proposal` helpers,
//! `IntentOutbox` monotonic IDs, and `IntentOutcome` accessors.

use std::error::Error;

use id_bevy_bridge::intent::{Intent, IntentDecodeError, IntentOutbox, IntentOutcome, Proposal};
use serde_json::json;

#[test]
fn proposal_upsert_and_retract_helpers_report_target_and_kind() {
    let upsert = Proposal::Upsert {
        id: "avatar:1".to_owned(),
        values: vec![
            ("pos.x".to_owned(), json!(12)),
            ("pos.y".to_owned(), json!(34)),
        ],
    };
    assert_eq!(upsert.entity_id(), "avatar:1");
    assert!(!upsert.is_retract());

    let retract = Proposal::Retract {
        id: "avatar:1".to_owned(),
    };
    assert_eq!(retract.entity_id(), "avatar:1");
    assert!(retract.is_retract());
}

#[test]
fn intent_round_trips_through_shell_contract_input_frame() -> Result<(), Box<dyn Error>> {
    let cases = [
        Intent {
            intent_id: 1,
            based_on: None,
            proposal: Proposal::Upsert {
                id: "entity:alpha".to_owned(),
                values: vec![("label".to_owned(), json!("player"))],
            },
        },
        Intent {
            intent_id: 42,
            based_on: Some(99),
            proposal: Proposal::Retract {
                id: "entity:alpha".to_owned(),
            },
        },
    ];

    for original in cases {
        let frame = original.to_input_frame();
        assert_eq!(frame["type"], "input");
        let Some(hex_str) = frame["data_hex"].as_str() else {
            return Err("expected data_hex string in input frame".into());
        };
        assert!(!hex_str.is_empty());
        assert_eq!(hex_str.len() % 2, 0);

        let decoded = Intent::from_input_frame(&frame)?;
        assert_eq!(decoded, original);
    }
    Ok(())
}

#[test]
fn intent_from_input_frame_classifies_malformed_frames() {
    let wrong_type = json!({
        "type": "view",
        "data_hex": "7b7d",
    });
    assert_eq!(
        Intent::from_input_frame(&wrong_type),
        Err(IntentDecodeError::NotInput)
    );

    let missing_hex = json!({
        "type": "input",
    });
    assert_eq!(
        Intent::from_input_frame(&missing_hex),
        Err(IntentDecodeError::NotInput)
    );

    let odd_hex = json!({
        "type": "input",
        "data_hex": "abc",
    });
    assert_eq!(
        Intent::from_input_frame(&odd_hex),
        Err(IntentDecodeError::BadHex)
    );

    let non_hex = json!({
        "type": "input",
        "data_hex": "zzzz",
    });
    assert_eq!(
        Intent::from_input_frame(&non_hex),
        Err(IntentDecodeError::BadHex)
    );

    // Valid hex for `"{}"` (missing required Intent fields).
    let bad_payload = json!({
        "type": "input",
        "data_hex": "7b7d",
    });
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

    let first = outbox.propose(
        None,
        Proposal::Upsert {
            id: "node:1".to_owned(),
            values: vec![("state".to_owned(), json!("idle"))],
        },
    );
    let second = outbox.propose(
        Some(7),
        Proposal::Retract {
            id: "node:1".to_owned(),
        },
    );

    assert_eq!(first, 1);
    assert_eq!(second, 2);
    assert!(!outbox.is_empty());
    assert_eq!(outbox.len(), 2);

    let queued = outbox.queued();
    assert_eq!(queued[0].intent_id, 1);
    assert_eq!(queued[0].based_on, None);
    assert_eq!(queued[0].proposal.entity_id(), "node:1");
    assert_eq!(queued[1].intent_id, 2);
    assert_eq!(queued[1].based_on, Some(7));
    assert!(queued[1].proposal.is_retract());
}

#[test]
fn intent_outcome_helpers_distinguish_confirmed_and_rejected() {
    let confirmed = IntentOutcome::Confirmed {
        intent_id: 11,
        position: 500,
    };
    assert_eq!(confirmed.intent_id(), 11);
    assert!(confirmed.is_confirmed());
    assert!(!confirmed.is_rejected());
    assert_eq!(confirmed.confirmed_position(), Some(500));

    let rejected = IntentOutcome::Rejected {
        intent_id: 12,
        reason: "stale base".to_owned(),
    };
    assert_eq!(rejected.intent_id(), 12);
    assert!(!rejected.is_confirmed());
    assert!(rejected.is_rejected());
    assert_eq!(rejected.confirmed_position(), None);
}
