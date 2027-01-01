//! Integration tests for `id_android_remote::chat` (#30232).

use id_android_remote::chat::{ChatLine, ChatLog, MAX_CHAT_BYTES, MAX_CHAT_LINES, chat_frame};
use id_android_remote::check_client_frame;
use serde_json::json;

#[test]
fn chat_frame_trims_and_enforces_control_and_byte_limits() {
    let built = chat_frame("  hello world  ");
    assert!(built.is_ok());
    if let Ok(frame) = built {
        assert_eq!(frame, json!({"type": "chat", "text": "hello world"}));
        assert_eq!(check_client_frame(&frame).ok().as_deref(), Some("chat"));
    }

    assert!(chat_frame("").is_err());
    assert!(chat_frame("   ").is_err());
    assert!(chat_frame("hello\nworld").is_err());

    let exact = "x".repeat(MAX_CHAT_BYTES);
    assert!(chat_frame(&exact).is_ok());

    let over = "x".repeat(MAX_CHAT_BYTES + 1);
    assert!(chat_frame(&over).is_err());
}

#[test]
fn chat_log_folds_snapshot_events_deduplicates_and_replaces_on_rejoin() {
    let mut log = ChatLog::default();
    assert!(log.lines().is_empty());

    let snapshot = json!({
        "type": "snapshot",
        "snapshot": {
            "participants": [
                {"id": 1, "display_name": "Ada"}
            ],
            "events": [
                {
                    "sequence": 1,
                    "participant_id": 1,
                    "kind": {"kind": "chat", "data": "first"}
                }
            ]
        }
    });
    assert!(log.fold(&snapshot));
    assert_eq!(
        log.lines(),
        vec![ChatLine {
            sequence: 1,
            who: "Ada".to_owned(),
            text: "first".to_owned(),
        }]
    );

    // Unknown participant falls back to `#id`; missing participant falls back to `someone`.
    assert!(log.fold(&json!({
        "type": "event",
        "event": {
            "sequence": 2,
            "participant_id": 9,
            "kind": {"kind": "chat", "data": "hi there"}
        }
    })));
    assert!(log.fold(&json!({
        "type": "event",
        "event": {
            "sequence": 3,
            "kind": {"kind": "chat", "data": "anon"}
        }
    })));

    // Duplicate or older sequence is ignored; non-chat event advances sequence without adding a line.
    assert!(!log.fold(&json!({
        "type": "event",
        "event": {
            "sequence": 3,
            "participant_id": 1,
            "kind": {"kind": "chat", "data": "dup"}
        }
    })));
    assert!(!log.fold(&json!({
        "type": "event",
        "event": {
            "sequence": 4,
            "participant_id": 1,
            "kind": {"kind": "move", "data": "north"}
        }
    })));

    assert_eq!(
        log.lines(),
        vec![
            ChatLine {
                sequence: 1,
                who: "Ada".to_owned(),
                text: "first".to_owned(),
            },
            ChatLine {
                sequence: 2,
                who: "#9".to_owned(),
                text: "hi there".to_owned(),
            },
            ChatLine {
                sequence: 3,
                who: "someone".to_owned(),
                text: "anon".to_owned(),
            },
        ]
    );

    // A fresh snapshot replaces the prior log cleanly.
    assert!(log.fold(&json!({
        "type": "snapshot",
        "snapshot": {
            "participants": [],
            "events": []
        }
    })));
    assert!(log.lines().is_empty());
}

#[test]
fn chat_log_caps_at_max_lines_and_scrubs_control_characters() {
    let mut log = ChatLog::default();
    let total = (MAX_CHAT_LINES + 5) as u64;
    for seq in 1..=total {
        assert!(log.fold(&json!({
            "type": "event",
            "event": {
                "sequence": seq,
                "participant_id": 7,
                "kind": {"kind": "chat", "data": format!("msg\t{seq}")}
            }
        })));
    }

    let lines = log.lines();
    assert_eq!(lines.len(), MAX_CHAT_LINES);
    assert_eq!(lines.first().map(|l| l.sequence), Some(6));
    assert_eq!(lines.last().map(|l| l.sequence), Some(total));
    assert_eq!(lines.first().map(|l| l.text.as_str()), Some("msg 6"));
}
