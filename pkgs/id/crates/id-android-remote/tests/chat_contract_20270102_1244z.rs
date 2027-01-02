//! Contract tests for `id_android_remote::chat` frame validation and `ChatLog` folding (Refs #30232).

use id_android_remote::chat::{ChatLine, ChatLog, MAX_CHAT_BYTES, MAX_CHAT_LINES, chat_frame};
use serde_json::{Value, json};

fn chat_event(sequence: u64, participant: Option<u64>, text: &str) -> Value {
    match participant {
        Some(id) => json!({
            "type": "event",
            "event": {
                "sequence": sequence,
                "participant_id": id,
                "kind": {"kind": "chat", "data": text},
            }
        }),
        None => json!({
            "type": "event",
            "event": {
                "sequence": sequence,
                "kind": {"kind": "chat", "data": text},
            }
        }),
    }
}

fn snapshot_with_events(participants: Value, events: Value) -> Value {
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
fn chat_frame_enforces_trim_single_line_and_utf8_byte_budget() {
    assert_eq!(MAX_CHAT_BYTES, 2048);
    assert_eq!(MAX_CHAT_LINES, 50);

    let Ok(trimmed) = chat_frame("  hello from phone  ") else {
        assert!(false, "trimmed chat line must succeed");
        return;
    };
    assert_eq!(trimmed, json!({"type": "chat", "text": "hello from phone"}));

    assert!(chat_frame("").is_err());
    assert!(chat_frame("   ").is_err());
    assert!(chat_frame("line1\nline2").is_err());
    assert!(chat_frame("line1\rline2").is_err());
    assert!(chat_frame("col1\tcol2").is_err());
    assert!(chat_frame("\u{1b}[31mred").is_err());

    let exact_ascii = "a".repeat(MAX_CHAT_BYTES);
    assert!(chat_frame(&exact_ascii).is_ok());

    let over_ascii = "a".repeat(MAX_CHAT_BYTES + 1);
    assert!(chat_frame(&over_ascii).is_err());

    // 4-byte UTF-8 character: 512 chars = 2048 bytes (ok); 513 chars = 2052 bytes (err).
    let exact_utf8 = "\u{1F600}".repeat(MAX_CHAT_BYTES / 4);
    assert_eq!(exact_utf8.len(), MAX_CHAT_BYTES);
    assert!(chat_frame(&exact_utf8).is_ok());

    let over_utf8 = "\u{1F600}".repeat((MAX_CHAT_BYTES / 4) + 1);
    assert!(over_utf8.len() > MAX_CHAT_BYTES);
    assert!(chat_frame(&over_utf8).is_err());
}

#[test]
fn chat_log_resolves_senders_deduplicates_and_scrubs_controls() {
    let mut log = ChatLog::default();
    assert!(!log.fold(&json!({"type": "ping"})));
    assert!(!log.fold(&snapshot_with_events(json!([]), json!([]))));

    let snap = snapshot_with_events(
        json!([
            {"id": 1, "display_name": "ada\nops"},
            {"id": 2, "display_name": "bo"}
        ]),
        json!([
            {"sequence": 1, "participant_id": 0, "kind": {"kind": "program_installed", "data": {}}},
            {"sequence": 2, "participant_id": 1, "kind": {"kind": "chat", "data": "welcome"}}
        ]),
    );
    assert!(log.fold(&snap));
    assert!(log.fold(&chat_event(3, Some(7), "joined late")));
    assert!(log.fold(&chat_event(4, None, "anon\u{1b}[0m")));

    // Repeats, out-of-order sequences, and non-string chat payloads are ignored.
    assert!(!log.fold(&chat_event(4, Some(2), "duplicate seq")));
    assert!(!log.fold(&chat_event(2, Some(2), "stale seq")));
    assert!(!log.fold(&json!({
        "type": "event",
        "event": {
            "sequence": 5,
            "participant_id": 2,
            "kind": {"kind": "chat", "data": 123}
        }
    })));

    assert_eq!(
        log.lines(),
        vec![
            ChatLine {
                sequence: 2,
                who: "ada ops".to_owned(),
                text: "welcome".to_owned(),
            },
            ChatLine {
                sequence: 3,
                who: "#7".to_owned(),
                text: "joined late".to_owned(),
            },
            ChatLine {
                sequence: 4,
                who: "someone".to_owned(),
                text: "anon [0m".to_owned(),
            },
        ]
    );

    let Ok(serialized) = serde_json::to_value(&log.lines()[0]) else {
        assert!(false, "ChatLine must serialize to JSON");
        return;
    };
    assert_eq!(
        serialized,
        json!({"sequence": 2, "who": "ada ops", "text": "welcome"})
    );
}

#[test]
fn chat_log_caps_history_truncates_long_lines_and_resets_on_rejoin() {
    let mut log = ChatLog::default();
    let long_msg = "z".repeat(520);
    assert!(log.fold(&chat_event(1, Some(1), &long_msg)));
    let first = &log.lines()[0];
    assert_eq!(first.text.chars().count(), 501);
    assert!(first.text.ends_with('…'));

    for seq in 2..=(MAX_CHAT_LINES as u64 + 10) {
        assert!(log.fold(&chat_event(seq, Some(1), "msg")));
    }
    let lines = log.lines();
    assert_eq!(lines.len(), MAX_CHAT_LINES);
    assert_eq!(lines[0].sequence, 11);
    assert_eq!(
        lines[MAX_CHAT_LINES - 1].sequence,
        MAX_CHAT_LINES as u64 + 10
    );

    // Empty rejoin snapshot clears prior lines and reports a change.
    assert!(log.fold(&snapshot_with_events(json!([]), json!([]))));
    assert!(log.lines().is_empty());
    // Subsequent empty snapshot reports no change.
    assert!(!log.fold(&snapshot_with_events(json!([]), json!([]))));
}
