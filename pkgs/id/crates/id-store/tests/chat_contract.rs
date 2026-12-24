#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::chat::{
    CHAT_MESSAGE_KIND, ChatError, ChatLink, ChatLinkKind, ChatMessage, ChatRateConfig,
    MAX_HINT_BYTES, MAX_LINKS, MAX_TEXT_BYTES, SEND_RATE_MAX, SEND_RATE_WINDOW_MS, SendRate,
    is_chat_message_kind,
};
use p2panda_core::Hash;

#[test]
fn chat_kind_and_constants_match_contract() {
    assert_eq!(CHAT_MESSAGE_KIND, "chat.message.v1");
    assert_eq!(MAX_TEXT_BYTES, 2_048);
    assert_eq!(MAX_LINKS, 16);
    assert_eq!(MAX_HINT_BYTES, 128);
    assert_eq!(SEND_RATE_MAX, 50);
    assert_eq!(SEND_RATE_WINDOW_MS, 10_000);
    assert!(is_chat_message_kind(CHAT_MESSAGE_KIND));
    assert!(!is_chat_message_kind("chat.other"));
}

#[test]
fn chat_link_checks_blob_hash_and_hint_limits() {
    let payload = b"hello chat blob";
    let link = ChatLink {
        kind: ChatLinkKind::Blob,
        hash: Hash::digest(payload),
        author: [7u8; 32],
        hint: Some("preview.txt".to_owned()),
    };
    assert_eq!(link.holders(), vec![[7u8; 32]]);
    assert!(link.check().is_ok());
    assert!(link.verify_blob(payload).is_ok());
    assert_eq!(link.verify_blob(b"tampered"), Err(ChatError::Hash));

    let event_link = ChatLink {
        kind: ChatLinkKind::Event,
        hash: Hash::digest(payload),
        author: [7u8; 32],
        hint: None,
    };
    assert_eq!(event_link.verify_blob(payload), Err(ChatError::NotBlob));

    let oversized_hint = ChatLink {
        kind: ChatLinkKind::Blob,
        hash: Hash::digest(payload),
        author: [7u8; 32],
        hint: Some("a".repeat(MAX_HINT_BYTES + 1)),
    };
    assert!(matches!(oversized_hint.check(), Err(ChatError::Hint(_))));
}

#[test]
fn chat_message_and_send_rate_enforce_bounds() {
    let msg = ChatMessage::new("hello world", Vec::new()).unwrap();
    assert_eq!(msg.text, "hello world");
    assert!(msg.check().is_ok());

    let mut rate = SendRate::new(ChatRateConfig {
        max: 2,
        window_ms: 1_000,
    });
    assert!(rate.admit(100));
    assert!(rate.admit(200));
    assert!(!rate.admit(500));
    assert!(rate.admit(1_101));
}
