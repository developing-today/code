//! Contract tests for `id_android_remote::chat` (#30232).

use id_android_remote::chat::{ChatLine, ChatLog, MAX_CHAT_BYTES, MAX_CHAT_LINES, chat_frame};
use serde_json::{Value, json};

fn chat_event(sequence: u64, participant_id: u64, text: &str) -> Value {
    json!({
        "type": "event",
        "event": {
            "sequence": sequence,
            "participant_id": participant_id,
            "kind": { "kind": "chat", "data": text },
        }
    })
}

fn snapshot_with(participants: Value, events: Value) -> Value {
    json!({
        "type": "snapshot",
        "snapshot": {
            "world_id": "lobby",
            "current_sequence": 10,
            "oldest_retained_sequence": 1,
            "participants": participants,
            "events": events,
        }
    })
}

#[test]
fn chat_frame_trims_whitespace_and_checks_contract_shape() -> anyhow::Result<()> {
    let frame = chat_frame("  hello world  ")?;
    assert_eq!(frame, json!({ "type": "chat", "text": "hello world" }));

    let boundary = "a".repeat(MAX_CHAT_BYTES);
    let max_frame = chat_frame(&boundary)?;
    assert_eq!(max_frame["text"].as_str(), Some(boundary.as_str()));
    Ok(())
}

#[test]
fn chat_frame_rejects_empty_control_chars_and_oversize_lines() {
    assert!(chat_frame("").is_err());
    assert!(chat_frame("   \t  ").is_err());
    assert!(chat_frame("line1\nline2").is_err());
    assert!(chat_frame("bell\u{0007}ring").is_err());
    assert!(chat_frame("cr\rhere").is_err());
    assert!(chat_frame(&"x".repeat(MAX_CHAT_BYTES + 1)).is_err());
}

#[test]
fn chat_log_resolves_snapshot_names_fallback_ids_and_missing_sender() {
    let mut log = ChatLog::default();
    let snap = snapshot_with(
        json!([
            { "id": 1, "display_name": "ada\tdev" },
            { "id": 2, "display_name": "bo" },
        ]),
        json!([
            {
                "sequence": 1,
                "participant_id": 2,
                "kind": { "kind": "chat", "data": "first" },
            }
        ]),
    );
    assert!(log.fold(&snap));
    assert!(log.fold(&chat_event(2, 1, "second")));
    assert!(log.fold(&chat_event(3, 42, "third")));
    assert!(log.fold(&json!({
        "type": "event",
        "event": {
            "sequence": 4,
            "kind": { "kind": "chat", "data": "anon" },
        }
    })));

    assert_eq!(
        log.lines(),
        vec![
            ChatLine {
                sequence: 1,
                who: "bo".to_owned(),
                text: "first".to_owned(),
            },
            ChatLine {
                sequence: 2,
                who: "ada dev".to_owned(),
                text: "second".to_owned(),
            },
            ChatLine {
                sequence: 3,
                who: "#42".to_owned(),
                text: "third".to_owned(),
            },
            ChatLine {
                sequence: 4,
                who: "someone".to_owned(),
                text: "anon".to_owned(),
            },
        ]
    );
}

#[test]
fn chat_log_ignores_stale_non_chat_and_malformed_events() {
    let mut log = ChatLog::default();
    assert!(!log.fold(&json!({ "type": "view", "sequence": 1, "data": "x" })));
    assert!(log.fold(&chat_event(5, 1, "kept")));
    assert!(!log.fold(&chat_event(5, 1, "duplicate")));
    assert!(!log.fold(&chat_event(4, 1, "older")));
    assert!(!log.fold(&json!({
        "type": "event",
        "event": { "sequence": 6, "participant_id": 1, "kind": { "kind": "input", "data": [] } }
    })));
    assert!(!log.fold(&json!({
        "type": "event",
        "event": { "sequence": 7, "participant_id": 1, "kind": { "kind": "chat", "data": 99 } }
    })));
    assert!(!log.fold(&json!({
        "type": "event",
        "event": { "participant_id": 1, "kind": { "kind": "chat", "data": "no seq" } }
    })));

    assert_eq!(log.lines().len(), 1);
    assert_eq!(log.lines()[0].sequence, 5);
}

#[test]
fn chat_log_caps_history_sanitizes_controls_and_truncates_long_text() {
    let mut log = ChatLog::default();
    for seq in 1..=(MAX_CHAT_LINES as u64 + 4) {
        assert!(log.fold(&chat_event(seq, 1, "msg")));
    }
    let lines = log.lines();
    assert_eq!(lines.len(), MAX_CHAT_LINES);
    assert_eq!(lines[0].sequence, 5);
    assert_eq!(
        lines[MAX_CHAT_LINES - 1].sequence,
        MAX_CHAT_LINES as u64 + 4
    );

    let long_msg = "z".repeat(520);
    assert!(log.fold(&chat_event(100, 1, &long_msg)));
    let latest = &log.lines()[MAX_CHAT_LINES - 1];
    assert!(latest.text.ends_with('…'));
    assert_eq!(latest.text.chars().count(), 501);

    assert!(log.fold(&chat_event(101, 1, "a\u{001b}[2Jb\nc")));
    let cleaned = &log.lines()[MAX_CHAT_LINES - 1];
    assert_eq!(cleaned.text, "a [2Jb c");
}

#[test]
fn chat_log_empty_snapshot_clears_existing_lines_and_reports_change() {
    let mut log = ChatLog::default();
    assert!(log.fold(&chat_event(1, 1, "before")));
    assert_eq!(log.lines().len(), 1);

    let empty_snap = snapshot_with(json!([]), json!([]));
    assert!(log.fold(&empty_snap));
    assert!(log.lines().is_empty());

    // A second empty snapshot does not change the already-empty log.
    assert!(!log.fold(&empty_snap));
}
