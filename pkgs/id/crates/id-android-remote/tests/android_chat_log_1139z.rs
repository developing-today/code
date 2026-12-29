//! Integration contract tests for `id-android-remote` chat frame validation
//! and `ChatLog` empty/snapshot folding (`Refs #1831`, `Refs #26044`,
//! `Refs #29663`).

use id_android_remote::chat::{ChatLog, MAX_CHAT_BYTES, MAX_CHAT_LINES, chat_frame};
use serde_json::json;

#[test]
fn chat_frame_validates_trim_controls_and_byte_limit() {
    assert_eq!(MAX_CHAT_LINES, 50);
    assert_eq!(MAX_CHAT_BYTES, 2048);

    let ok = match chat_frame("  hello world  ") {
        Ok(frame) => frame,
        Err(_) => {
            assert!(false, "expected trimmed chat message to build a frame");
            return;
        }
    };
    assert_eq!(ok["type"], "chat");
    assert_eq!(ok["text"], "hello world");

    assert!(chat_frame("").is_err());
    assert!(chat_frame("   \t  ").is_err());
    assert!(chat_frame("line1\nline2").is_err());
    assert!(chat_frame(&"a".repeat(MAX_CHAT_BYTES + 1)).is_err());
}

#[test]
fn chat_log_starts_empty_and_ignores_unrelated_or_empty_snapshots() {
    let mut log = ChatLog::default();
    assert!(log.lines().is_empty());

    assert!(!log.fold(&json!({"type": "heartbeat"})));
    assert!(log.lines().is_empty());

    assert!(!log.fold(&json!({
        "type": "snapshot",
        "snapshot": {
            "participants": [{"id": 1, "display_name": "Alice"}],
            "events": []
        }
    })));
    assert!(log.lines().is_empty());
}
