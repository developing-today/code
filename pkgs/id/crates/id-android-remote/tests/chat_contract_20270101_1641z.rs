//! Integration contract tests for `id_android_remote::chat` (Refs #1831, #30232).
//!
//! Locks `MAX_CHAT_LINES`, `MAX_CHAT_BYTES`, `chat_frame` trimming and input
//! validation, and `ChatLog` folding/dedup behavior without modifying
//! production code.

use id_android_remote::chat::{ChatLog, MAX_CHAT_BYTES, MAX_CHAT_LINES, chat_frame};
use serde_json::json;

#[test]
fn constants_match_world_chat_contract() {
    assert_eq!(MAX_CHAT_LINES, 50);
    assert_eq!(MAX_CHAT_BYTES, 2048);
}

#[test]
fn chat_frame_trims_valid_text_and_rejects_empty_control_or_oversize() {
    let ok = chat_frame("  hello world  ");
    assert!(ok.is_ok());
    if let Ok(frame) = ok {
        assert_eq!(frame["type"], "chat");
        assert_eq!(frame["text"], "hello world");
    }

    assert!(chat_frame("").is_err());
    assert!(chat_frame("   \t  ").is_err());
    assert!(chat_frame("line1\nline2").is_err());
    assert!(chat_frame("bell\u{0007}here").is_err());

    let exact = "a".repeat(MAX_CHAT_BYTES);
    assert!(chat_frame(&exact).is_ok());

    let over = "a".repeat(MAX_CHAT_BYTES + 1);
    assert!(chat_frame(&over).is_err());
}

#[test]
fn chat_log_ignores_non_chat_frames_and_starts_empty() {
    let mut log = ChatLog::default();
    assert!(log.lines().is_empty());
    assert!(!log.fold(&json!({"type": "records", "rows": []})));
    assert!(log.lines().is_empty());
}
