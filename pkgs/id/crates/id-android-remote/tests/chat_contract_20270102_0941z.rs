//! Contract tests for `id_android_remote::chat` (Refs #30232).

use anyhow::Result;
use id_android_remote::chat::{ChatLine, ChatLog, MAX_CHAT_BYTES, MAX_CHAT_LINES, chat_frame};
use id_android_remote::{
    RemoteInputRefusal, RemoteSessionUpdate, check_client_frame, parse_session_update,
};
use serde_json::{Value, json};

fn chat_event(sequence: u64, participant: Option<u64>, text: &str) -> Value {
    let mut event = json!({
        "sequence": sequence,
        "kind": {"kind": "chat", "data": text},
    });
    if let Some(id) = participant {
        event["participant_id"] = json!(id);
    }
    json!({"type": "event", "event": event})
}

fn snapshot_frame(participants: Value, events: Value) -> Value {
    json!({
        "type": "snapshot",
        "snapshot": {
            "world_id": "lobby",
            "current_sequence": 2,
            "oldest_retained_sequence": 1,
            "participants": participants,
            "events": events,
        }
    })
}

#[test]
fn chat_frame_trims_and_enforces_byte_and_control_char_bounds() -> Result<()> {
    let trimmed = chat_frame("   hello android world   ")?;
    assert_eq!(
        trimmed,
        json!({"type": "chat", "text": "hello android world"})
    );
    assert_eq!(check_client_frame(&trimmed)?, "chat");

    let exact_ascii = "a".repeat(MAX_CHAT_BYTES);
    let exact_frame = chat_frame(&exact_ascii)?;
    assert_eq!(exact_frame["text"].as_str(), Some(exact_ascii.as_str()));
    assert!(chat_frame(&"a".repeat(MAX_CHAT_BYTES + 1)).is_err());

    // Multi-byte UTF-8 boundary: 4-byte emoji repeated MAX_CHAT_BYTES / 4 times.
    let emoji_count = MAX_CHAT_BYTES / 4;
    let exact_utf8 = "\u{1F680}".repeat(emoji_count);
    assert_eq!(exact_utf8.len(), MAX_CHAT_BYTES);
    assert!(chat_frame(&exact_utf8).is_ok());
    assert!(chat_frame(&format!("{exact_utf8}x")).is_err());

    for invalid in [
        "", "   ", "a\nb", "a\rb", "a\tb", "a\0b", "a\u{1b}b", "a\u{7f}b",
    ] {
        assert!(
            chat_frame(invalid).is_err(),
            "expected chat_frame to reject {invalid:?}"
        );
    }
    Ok(())
}

#[test]
fn chat_log_snapshot_resets_history_and_cleans_participant_names() {
    let mut log = ChatLog::default();
    let empty_snap = snapshot_frame(json!([]), json!([]));
    assert!(!log.fold(&empty_snap));
    assert!(log.lines().is_empty());

    let snap = snapshot_frame(
        json!([
            {"id": 1, "display_name": "ada\u{7}\tlovelace"},
            {"id": 2, "display_name": "bo"}
        ]),
        json!([
            {"sequence": 1, "participant_id": 1, "kind": {"kind": "chat", "data": "first"}},
            {"sequence": 2, "participant_id": 2, "kind": {"kind": "input", "data": [10]}},
        ]),
    );
    assert!(log.fold(&snap));
    assert_eq!(
        log.lines(),
        vec![ChatLine {
            sequence: 1,
            who: "ada  lovelace".to_owned(),
            text: "first".to_owned(),
        }]
    );

    // Rejoining with an empty snapshot clears prior lines and reports a change.
    assert!(log.fold(&empty_snap));
    assert!(log.lines().is_empty());

    // After reset, sequence 1 is accepted again, and missing participant_id uses "someone".
    assert!(log.fold(&chat_event(1, None, "anon hello")));
    assert!(log.fold(&chat_event(2, Some(42), "late joiner")));
    assert_eq!(
        log.lines(),
        vec![
            ChatLine {
                sequence: 1,
                who: "someone".to_owned(),
                text: "anon hello".to_owned(),
            },
            ChatLine {
                sequence: 2,
                who: "#42".to_owned(),
                text: "late joiner".to_owned(),
            },
        ]
    );
}

#[test]
fn chat_log_deduplicates_sequences_and_ignores_malformed_or_non_chat_events() {
    let mut log = ChatLog::default();
    assert!(log.fold(&chat_event(5, Some(1), "at five")));
    // Duplicate and older sequences are rejected.
    assert!(!log.fold(&chat_event(5, Some(1), "duplicate five")));
    assert!(!log.fold(&chat_event(4, Some(1), "stale four")));

    // A non-chat event advances last_sequence even though it adds no chat line.
    let non_chat = json!({
        "type": "event",
        "event": {"sequence": 10, "participant_id": 1, "kind": {"kind": "input", "data": []}}
    });
    assert!(!log.fold(&non_chat));
    assert!(!log.fold(&chat_event(9, Some(1), "before ten")));
    assert!(log.fold(&chat_event(11, Some(1), "after ten")));

    // Missing sequence, non-string chat data, and unrelated frame types return false.
    assert!(!log.fold(&json!({
        "type": "event",
        "event": {"participant_id": 1, "kind": {"kind": "chat", "data": "no seq"}}
    })));
    assert!(!log.fold(&json!({
        "type": "event",
        "event": {"sequence": 12, "participant_id": 1, "kind": {"kind": "chat", "data": 123}}
    })));
    assert!(!log.fold(&json!({"type": "view", "sequence": 13, "data": "screen"})));

    assert_eq!(log.lines().len(), 2);
    assert_eq!(log.lines()[0].sequence, 5);
    assert_eq!(log.lines()[1].sequence, 11);
}

#[test]
fn chat_log_caps_line_history_and_truncates_overlong_messages() {
    let mut log = ChatLog::default();
    let total = MAX_CHAT_LINES + 12;
    for seq in 1..=(total as u64) {
        assert!(log.fold(&chat_event(seq, Some(7), &format!("msg-{seq}"))));
    }
    let lines = log.lines();
    assert_eq!(lines.len(), MAX_CHAT_LINES);
    assert_eq!(lines[0].sequence, 13);
    assert_eq!(lines[MAX_CHAT_LINES - 1].sequence, total as u64);

    let exact_500 = "z".repeat(500);
    assert!(log.fold(&chat_event(1000, Some(7), &exact_500)));
    let over_500 = format!("{}\u{1b}tail", "q".repeat(505));
    assert!(log.fold(&chat_event(1001, Some(7), &over_500)));

    let updated = log.lines();
    let last_two = &updated[updated.len() - 2..];
    assert_eq!(last_two[0].text, exact_500);
    assert_eq!(last_two[1].text.chars().count(), 501);
    assert!(last_two[1].text.ends_with('\u{2026}'));
}

#[test]
fn chat_line_serializes_and_session_update_routes_chat_events_and_rate_limits() -> Result<()> {
    let line = ChatLine {
        sequence: 9,
        who: "ada".to_owned(),
        text: "ready".to_owned(),
    };
    assert_eq!(
        serde_json::to_value(&line)?,
        json!({"sequence": 9, "who": "ada", "text": "ready"})
    );

    let event = chat_event(9, Some(1), "ready");
    assert_eq!(
        parse_session_update(&event)?,
        Some(RemoteSessionUpdate::Event(event))
    );

    let limited = json!({
        "type": "error",
        "message": "chat refused: slow down",
        "code": "rate_limited",
        "retryable": true,
    });
    assert_eq!(
        parse_session_update(&limited)?,
        Some(RemoteSessionUpdate::InputRefused(RemoteInputRefusal {
            event: "chat".to_owned(),
            reason: "rate_limited".to_owned(),
        }))
    );
    Ok(())
}
