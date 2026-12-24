#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;

use id_store::chat::{
    CHAT_MESSAGE_KIND, ChatError, ChatLink, ChatLinkKind, ChatMessage, ChatRateConfig, ChatRecord,
    MAX_TEXT_BYTES, SendRate, is_chat_message_kind, project, visible_history,
};
use id_store::policy::History;
use p2panda_core::Hash;

#[test]
fn chat_message_validation_and_kind_check() {
    assert!(is_chat_message_kind(CHAT_MESSAGE_KIND));
    assert!(!is_chat_message_kind("note.create"));

    let msg = ChatMessage::new("Hello, world!", vec![]).unwrap();
    msg.check().unwrap();

    let too_long = "x".repeat(MAX_TEXT_BYTES + 1);
    assert!(matches!(
        ChatMessage::new(&too_long, vec![]),
        Err(ChatError::Text(_))
    ));
}

#[test]
fn chat_link_blob_verification_and_holders() {
    let data = b"attachment bytes";
    let hash = Hash::digest(data);
    let author = [7u8; 32];
    let link = ChatLink {
        kind: ChatLinkKind::Blob,
        hash,
        author,
        hint: Some("img.png".to_owned()),
    };
    link.check().unwrap();
    link.verify_blob(data).unwrap();
    assert_eq!(link.verify_blob(b"wrong"), Err(ChatError::Hash));
    assert_eq!(link.holders(), vec![author]);

    let event_link = ChatLink {
        kind: ChatLinkKind::Event,
        hash,
        author,
        hint: None,
    };
    assert_eq!(event_link.verify_blob(data), Err(ChatError::NotBlob));
}

#[test]
fn project_orders_causally_and_visible_history_respects_from_join() {
    let h1 = Hash::digest(b"msg-1");
    let h2 = Hash::digest(b"msg-2");
    let join = Hash::digest(b"join");
    let author = [1u8; 32];

    let r1 = ChatRecord {
        id: h1,
        author,
        after: vec![],
        backlink: None,
        message: ChatMessage::new("before join", vec![]).unwrap(),
    };
    let r2 = ChatRecord {
        id: h2,
        author,
        after: vec![join],
        backlink: Some(h1),
        message: ChatMessage::new("after join", vec![]).unwrap(),
    };
    let timeline = project(vec![r2.clone(), r1.clone()]);
    assert_eq!(timeline[0].id, h1);
    assert_eq!(timeline[1].id, h2);

    let mut parents = HashMap::new();
    parents.insert(h2, vec![join, h1]);
    let visible = visible_history(timeline, &History::FromJoin, Some(&join), &parents);
    assert_eq!(visible.len(), 1);
    assert_eq!(visible[0].id, h2);
}

#[test]
fn send_rate_enforces_max_in_sliding_window() {
    let mut rate = SendRate::new(ChatRateConfig {
        max: 2,
        window_ms: 1_000,
    });
    assert!(rate.admit(100));
    assert!(rate.admit(200));
    assert!(!rate.admit(300));
    assert!(rate.admit(1_101));
}
