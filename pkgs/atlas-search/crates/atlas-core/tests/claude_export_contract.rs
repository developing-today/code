//! Contract tests for `atlas_core::claude_export`.

use atlas_core::claude_export::{claude_export_record, parse_claude_export};
use serde_json::json;

#[test]
fn empty_conversation_returns_none() {
    let empty = json!({"uuid": "u-1", "name": "Empty", "chat_messages": []});
    assert!(claude_export_record(&empty, "conversations.json").is_none());
}

#[test]
fn parse_claude_export_handles_empty_array_and_invalid_json() {
    let parsed = parse_claude_export("conversations.json", b"[]").expect("empty array is valid");
    assert!(parsed.is_empty());
    assert!(parse_claude_export("conversations.json", b"{bad").is_err());
}
