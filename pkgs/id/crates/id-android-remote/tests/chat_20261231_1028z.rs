//! Integration tests for `id_android_remote::chat` frame validation and `ChatLog` folding.
//!
//! Refs #30232.

use id_android_remote::chat::{ChatLine, ChatLog, MAX_CHAT_BYTES, MAX_CHAT_LINES, chat_frame};
use serde_json::json;

#[test]
fn chat_frame_trims_validates_control_chars_and_enforces_byte_cap() {
    let ok = chat_frame("  hello world  ");
    assert!(ok.is_ok());
    if let Ok(frame) = ok {
        assert_eq!(frame, json!({"type": "chat", "text": "hello world"}));
    }

    // Exact MAX_CHAT_BYTES accepted; +1 byte rejected.
    let exact = "a".repeat(MAX_CHAT_BYTES);
    assert!(chat_frame(&exact).is_ok());
    let over = "a".repeat(MAX_CHAT_BYTES + 1);
    assert!(chat_frame(&over).is_err());

    // Blank and control-character lines rejected locally.
    assert!(chat_frame("").is_err());
    assert!(chat_frame("   \t  ").is_err());
    assert!(chat_frame("line1\nline2").is_err());
    assert!(chat_frame("esc\u{001b}[31m").is_err());
}

#[test]
fn chat_log_folds_snapshot_events_deduplicates_and_sanitizes_controls() {
    let mut log = ChatLog::default();
    assert!(log.lines().is_empty());

    let snap = json!({
        "type": "snapshot",
        "snapshot": {
            "world_id": "room-1",
            "current_sequence": 2,
            "oldest_retained_sequence": 1,
            "participants": [
                {"id": 1, "display_name": "ada\tdev"},
                {"id": 2, "display_name": "lin"}
            ],
            "events": [
                {"sequence": 1, "participant_id": 0, "kind": {"kind": "program_installed", "data": {}}},
                {"sequence": 2, "participant_id": 1, "kind": {"kind": "chat", "data": "welcome"}}
            ]
        }
    });
    assert!(log.fold(&snap));
    assert_eq!(
        log.lines(),
        vec![ChatLine {
            sequence: 2,
            who: "ada dev".to_owned(),
            text: "welcome".to_owned(),
        }]
    );

    // Duplicate or older sequence is ignored.
    let dup = json!({
        "type": "event",
        "event": {"sequence": 2, "participant_id": 1, "kind": {"kind": "chat", "data": "dup"}}
    });
    assert!(!log.fold(&dup));

    // Unknown participant falls back to `#id`; missing participant_id falls back to `someone`.
    let late = json!({
        "type": "event",
        "event": {"sequence": 3, "participant_id": 99, "kind": {"kind": "chat", "data": "hi\nthere"}}
    });
    let anon = json!({
        "type": "event",
        "event": {"sequence": 4, "kind": {"kind": "chat", "data": "anon"}}
    });
    assert!(log.fold(&late));
    assert!(log.fold(&anon));

    let lines = log.lines();
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[1].who, "#99");
    assert_eq!(lines[1].text, "hi there");
    assert_eq!(lines[2].who, "someone");
    assert_eq!(lines[2].text, "anon");
}

#[test]
fn chat_log_caps_history_at_max_chat_lines_and_resets_on_rejoin_snapshot() {
    let mut log = ChatLog::default();
    for seq in 1..=(MAX_CHAT_LINES as u64 + 10) {
        let ev = json!({
            "type": "event",
            "event": {"sequence": seq, "participant_id": 1, "kind": {"kind": "chat", "data": format!("msg-{seq}")}}
        });
        assert!(log.fold(&ev));
    }

    let lines = log.lines();
    assert_eq!(lines.len(), MAX_CHAT_LINES);
    assert_eq!(lines[0].sequence, 11);
    assert_eq!(
        lines[MAX_CHAT_LINES - 1].sequence,
        MAX_CHAT_LINES as u64 + 10
    );

    // Rejoin snapshot with empty events clears previous lines and returns true.
    let empty_snap = json!({
        "type": "snapshot",
        "snapshot": {"participants": [], "events": []}
    });
    assert!(log.fold(&empty_snap));
    assert!(log.lines().is_empty());
    // Folding a second empty snapshot reports no change.
    assert!(!log.fold(&empty_snap));
}
