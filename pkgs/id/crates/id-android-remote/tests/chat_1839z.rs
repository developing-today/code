#![allow(missing_docs)]

use anyhow::{Result, ensure};
use id_android_remote::chat::{ChatLine, ChatLog, MAX_CHAT_BYTES, MAX_CHAT_LINES, chat_frame};
use serde_json::{Value, json};

fn chat_event(sequence: u64, participant: u64, text: &str) -> Value {
    json!({
        "type": "event",
        "event": {
            "sequence": sequence,
            "participant_id": participant,
            "kind": {"kind": "chat", "data": text},
        }
    })
}

fn snapshot_with_events(events: Value) -> Value {
    json!({
        "type": "snapshot",
        "snapshot": {
            "world_id": "lobby",
            "current_sequence": 2,
            "oldest_retained_sequence": 1,
            "participants": [
                {"id": 1, "display_name": "alice"},
                {"id": 2, "display_name": "bob\u{0007}"},
            ],
            "events": events,
        }
    })
}

#[test]
fn chat_frame_trims_and_enforces_size_and_control_limits() -> Result<()> {
    let trimmed = chat_frame("   hello world   ")?;
    assert_eq!(trimmed, json!({"type": "chat", "text": "hello world"}));

    let at_limit = "a".repeat(MAX_CHAT_BYTES);
    let exact = chat_frame(&at_limit)?;
    assert_eq!(exact["text"], at_limit);

    assert!(chat_frame("").is_err());
    assert!(chat_frame("   \t  ").is_err());
    assert!(chat_frame("line1\nline2").is_err());
    assert!(chat_frame("line1\rline2").is_err());
    assert!(chat_frame("tab\there").is_err());
    assert!(chat_frame("esc\u{1b}[31mred").is_err());
    assert!(chat_frame(&"b".repeat(MAX_CHAT_BYTES + 1)).is_err());

    // Multi-byte UTF-8 boundary: 2-byte char repeated exceeds MAX_CHAT_BYTES in bytes.
    let multibyte = "é".repeat(MAX_CHAT_BYTES / 2 + 1);
    ensure!(multibyte.len() > MAX_CHAT_BYTES, "expected byte overflow");
    assert!(chat_frame(&multibyte).is_err());
    Ok(())
}

#[test]
fn chat_log_resolves_names_fallbacks_and_ignores_malformed_events() {
    let mut log = ChatLog::default();
    let snap = snapshot_with_events(json!([
        {"sequence": 1, "participant_id": 0, "kind": {"kind": "program_installed", "data": {}}},
        {"sequence": 2, "participant_id": 2, "kind": {"kind": "chat", "data": "welcome"}},
    ]));
    assert!(log.fold(&snap));
    assert!(log.fold(&chat_event(3, 1, "hey")));
    assert!(log.fold(&chat_event(4, 77, "late")));

    // Missing participant_id falls back to "someone".
    let anon = json!({
        "type": "event",
        "event": {
            "sequence": 5,
            "kind": {"kind": "chat", "data": "anonymous"},
        }
    });
    assert!(log.fold(&anon));

    // Malformed events (no sequence or non-string chat data) are ignored.
    assert!(!log.fold(&json!({
        "type": "event",
        "event": {"participant_id": 1, "kind": {"kind": "chat", "data": "no seq"}}
    })));
    assert!(!log.fold(&json!({
        "type": "event",
        "event": {"sequence": 6, "participant_id": 1, "kind": {"kind": "chat", "data": 123}}
    })));

    let lines = log.lines();
    assert_eq!(lines.len(), 4);
    assert_eq!(
        lines[0],
        ChatLine {
            sequence: 2,
            who: "bob ".to_owned(),
            text: "welcome".to_owned(),
        }
    );
    assert_eq!(lines[1].who, "alice");
    assert_eq!(lines[2].who, "#77");
    assert_eq!(lines[3].who, "someone");
    assert_eq!(lines[3].text, "anonymous");
}

#[test]
fn chat_log_enforces_monotonic_sequences_and_ignores_other_frames() {
    let mut log = ChatLog::default();
    assert!(log.fold(&chat_event(10, 1, "first")));
    // Duplicate or older sequence is ignored.
    assert!(!log.fold(&chat_event(10, 1, "dup")));
    assert!(!log.fold(&chat_event(9, 1, "older")));

    // Non-chat event advances last_sequence without adding a line.
    let non_chat = json!({
        "type": "event",
        "event": {"sequence": 15, "participant_id": 1, "kind": {"kind": "input", "data": [65]}}
    });
    assert!(!log.fold(&non_chat));
    assert!(!log.fold(&chat_event(14, 1, "stale-after-input")));
    assert!(log.fold(&chat_event(16, 1, "fresh")));

    // Unrelated frame types return false.
    assert!(!log.fold(&json!({"type": "view", "sequence": 17})));
    assert!(!log.fold(&json!({"no_type": true})));

    let sequences: Vec<u64> = log.lines().into_iter().map(|line| line.sequence).collect();
    assert_eq!(sequences, vec![10, 16]);
}

#[test]
fn chat_log_caps_line_count_and_sanitizes_long_messages() {
    let mut log = ChatLog::default();
    let total = MAX_CHAT_LINES as u64 + 10;
    for seq in 1..=total {
        assert!(log.fold(&chat_event(seq, 1, &format!("msg-{seq}"))));
    }
    let lines = log.lines();
    assert_eq!(lines.len(), MAX_CHAT_LINES);
    assert_eq!(lines[0].sequence, 11);
    assert_eq!(lines[MAX_CHAT_LINES - 1].sequence, total);

    // Control characters become spaces and text > 500 chars gets an ellipsis.
    let long_raw = format!("{}\n{}", "x".repeat(500), "tail");
    assert!(log.fold(&chat_event(total + 1, 1, &long_raw)));
    let newest = &log.lines()[MAX_CHAT_LINES - 1];
    assert_eq!(newest.text.chars().count(), 501);
    assert!(newest.text.ends_with('…'));
    assert!(!newest.text.chars().any(char::is_control));
}

#[test]
fn chat_log_rejoin_snapshot_clears_and_serializes_lines() -> Result<()> {
    let mut log = ChatLog::default();
    let empty_snap = snapshot_with_events(json!([]));
    // Empty snapshot on an already-empty log reports no change.
    assert!(!log.fold(&empty_snap));

    assert!(log.fold(&chat_event(20, 1, "before rejoin")));
    // Empty snapshot on a populated log clears lines and reports change.
    assert!(log.fold(&empty_snap));
    assert!(log.lines().is_empty());

    // Sequence numbering restarts after snapshot.
    assert!(log.fold(&chat_event(1, 1, "after rejoin")));
    let serialized = serde_json::to_value(&log.lines()[0])?;
    assert_eq!(
        serialized,
        json!({"sequence": 1, "who": "alice", "text": "after rejoin"})
    );
    Ok(())
}
