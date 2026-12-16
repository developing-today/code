//! Contract tests for `atlas_core::chatgpt`.

use atlas_core::chatgpt::{chatgpt_record, parse_chatgpt_shard, walk_chatgpt_conversation};
use serde_json::json;

#[test]
fn empty_conversation_yields_no_messages_or_record() {
    let empty = json!({"id": "conv-1", "title": "Empty", "mapping": {}});
    assert!(walk_chatgpt_conversation(&empty).is_empty());
    assert!(chatgpt_record(&empty, "export.json").is_none());
}

#[test]
fn parse_chatgpt_shard_handles_empty_array_and_rejects_invalid_json() {
    let parsed = parse_chatgpt_shard("conversations.json", b"[]").expect("empty array is valid");
    assert!(parsed.is_empty());
    assert!(parse_chatgpt_shard("conversations.json", b"{not-json").is_err());
}
