//! Contract tests for `atlas_core::chats_sweep`.

use atlas_core::chats_sweep::{
    ChatsDropKind, FileMark, CURSOR_FILE, DEFAULT_SETTLE_SECS, FILE_REF_PREFIX, SOURCE_REF_PREFIX,
};

#[test]
fn sweep_constants_and_drop_kind_parsing() {
    assert_eq!(CURSOR_FILE, "chats-cursor.json");
    assert_eq!(SOURCE_REF_PREFIX, "chat-export:");
    assert_eq!(FILE_REF_PREFIX, "chat-export-file:");
    assert_eq!(DEFAULT_SETTLE_SECS, 120);

    assert_eq!(ChatsDropKind::parse("muse"), Some(ChatsDropKind::Muse));
    assert_eq!(
        ChatsDropKind::parse("claude-export"),
        Some(ChatsDropKind::ClaudeExport)
    );
    assert_eq!(
        ChatsDropKind::parse("claude"),
        Some(ChatsDropKind::ClaudeExport)
    );
    assert_eq!(ChatsDropKind::parse("unknown"), None);
}

#[test]
fn file_mark_and_drop_kind_serde_roundtrip() {
    let mark = FileMark {
        size: 1024,
        mtime_unix: 1_700_000_000,
        content_sha256: "b".repeat(64),
    };
    let json = serde_json::to_string(&mark).expect("serialize");
    let decoded: FileMark = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(decoded, mark);

    let kind_json = serde_json::to_string(&ChatsDropKind::ClaudeExport).expect("serialize kind");
    assert_eq!(kind_json, "\"claude-export\"");
}
