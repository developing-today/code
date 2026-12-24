#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_bevy_bridge::intent::{Intent, IntentDecodeError, IntentOutbox, Proposal};
use serde_json::json;

#[test]
fn intent_input_frame_roundtrips_and_rejects_non_input_frames() {
    let intent = Intent {
        intent_id: 7,
        based_on: Some(3),
        proposal: Proposal::Upsert {
            id: "node-1".to_owned(),
            values: vec![("world:name".to_owned(), json!("Tower"))],
        },
    };
    let frame = intent.to_input_frame();
    let decoded = Intent::from_input_frame(&frame).unwrap();
    assert_eq!(decoded, intent);

    let bad = Intent::from_input_frame(&json!({"type": "other"})).unwrap_err();
    assert!(matches!(bad, IntentDecodeError::NotInput));
}

#[test]
fn intent_outbox_assigns_monotonic_ids() {
    let mut outbox = IntentOutbox::default();
    let id1 = outbox.propose(None, Proposal::Retract { id: "a".to_owned() });
    let id2 = outbox.propose(Some(1), Proposal::Retract { id: "b".to_owned() });
    assert!(id2 > id1);
    assert_eq!(outbox.queued().len(), 2);
}
