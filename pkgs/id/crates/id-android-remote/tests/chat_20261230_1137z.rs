//! Integration tests for `id_android_remote::chat` frame construction,
//! snapshot/event folding, sequence deduplication, participant naming, and
//! bounded history windowing (Refs #30232).

use id_android_remote::chat::{ChatLine, ChatLog, MAX_CHAT_BYTES, MAX_CHAT_LINES, chat_frame};
use serde_json::json;

#[test]
fn chat_frame_trims_valid_messages_and_rejects_invalid_inputs()
-> Result<(), Box<dyn std::error::Error>> {
    let frame = chat_frame("  hello world  ")?;
    assert_eq!(frame["type"], "chat");
    assert_eq!(frame["text"], "hello world");

    let exact_max = "a".repeat(MAX_CHAT_BYTES);
    let max_frame = chat_frame(&exact_max)?;
    assert_eq!(max_frame["text"], exact_max);

    assert!(chat_frame("   ").is_err());
    assert!(
        chat_frame(
            "line1
line2"
        )
        .is_err()
    );
    assert!(chat_frame("bellchar").is_err());

    let too_long = "b".repeat(MAX_CHAT_BYTES + 1);
    assert!(chat_frame(&too_long).is_err());
    Ok(())
}

#[test]
fn chat_log_folds_snapshot_events_deduplicates_sequences_and_names_senders() {
    let mut log = ChatLog::default();
    let snapshot = json!({
        "type": "snapshot",
        "snapshot": {
            "participants": [
                {"id": 1, "display_name": "Ada"},
            ],
            "events": [
                {
                    "sequence": 10,
                    "participant_id": 1,
                    "kind": {"kind": "chat", "data": "welcome"},
                },
                {
                    "sequence": 11,
                    "participant_id": 2,
                    "kind": {"kind": "other", "data": "ignored"},
                },
            ],
        },
    });
    assert!(log.fold(&snapshot));
    assert_eq!(
        log.lines(),
        vec![ChatLine {
            sequence: 10,
            who: String::from("Ada"),
            text: String::from("welcome"),
        }]
    );

    // Duplicate or older sequence is ignored.
    assert!(!log.fold(&json!({
        "type": "event",
        "event": {
            "sequence": 10,
            "participant_id": 1,
            "kind": {"kind": "chat", "data": "duplicate"},
        },
    })));

    // Unknown participant falls back to `#id`, missing participant to `someone`.
    assert!(log.fold(&json!({
        "type": "event",
        "event": {
            "sequence": 12,
            "participant_id": 99,
            "kind": {"kind": "chat", "data": "hi	there"},
        },
    })));
    assert!(log.fold(&json!({
        "type": "event",
        "event": {
            "sequence": 13,
            "kind": {"kind": "chat", "data": "anonymous"},
        },
    })));

    let lines = log.lines();
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[1].who, "#99");
    assert_eq!(lines[1].text, "hi there");
    assert_eq!(lines[2].who, "someone");
    assert_eq!(lines[2].text, "anonymous");

    // Unrelated frame types return false without changing the log.
    assert!(!log.fold(&json!({"type": "pong"})));
    assert_eq!(log.lines().len(), 3);
}

#[test]
fn chat_log_caps_history_to_max_lines_and_replaces_on_rejoin_snapshot() {
    let mut log = ChatLog::default();
    let total = (MAX_CHAT_LINES as u64) + 7;
    for seq in 1..=total {
        assert!(log.fold(&json!({
            "type": "event",
            "event": {
                "sequence": seq,
                "participant_id": 1,
                "kind": {"kind": "chat", "data": format!("msg-{seq}")},
            },
        })));
    }

    let lines = log.lines();
    assert_eq!(lines.len(), MAX_CHAT_LINES);
    assert_eq!(lines[0].sequence, 8);
    assert_eq!(lines[MAX_CHAT_LINES - 1].sequence, total);

    // A fresh empty rejoin snapshot clears prior lines and reports change.
    assert!(log.fold(&json!({
        "type": "snapshot",
        "snapshot": {
            "participants": [],
            "events": [],
        },
    })));
    assert!(log.lines().is_empty());
}
