//! Cross-platform parity tests for `id_android_remote::chat` and
//! `id_android_remote::documents` (#30232, #30953, #1831, #25105).

use anyhow::{Result, ensure};
use id_android_remote::chat::{
    ChatLine, ChatLog, MAX_CHAT_BYTES, MAX_CHAT_LINES, chat_frame,
};
use id_android_remote::documents::{
    MAX_DOCUMENT_CHARS, MAX_DOCUMENT_NAMES, MAX_NAME_BYTES, document_frame, document_text,
    documents_frame, documents_page,
};
use serde_json::json;

#[test]
fn chat_frame_trims_and_enforces_bounds() -> Result<()> {
    let trimmed = chat_frame(" hello android shell ")?;
    assert_eq!(trimmed, json!({ "type": "chat", "text": "hello android shell" }));

    let exact_limit = "a".repeat(MAX_CHAT_BYTES);
    let at_limit = chat_frame(&exact_limit)?;
    assert_eq!(at_limit["text"], exact_limit);

    ensure!(chat_frame("").is_err(), "empty chat must be rejected");
    ensure!(chat_frame(" \t ").is_err(), "whitespace-only chat must be rejected");
    ensure!(chat_frame("line1\nline2").is_err(), "newline control char must be rejected");
    ensure!(chat_frame("bell\x07char").is_err(), "control char must be rejected");
    ensure!(
        chat_frame(&"a".repeat(MAX_CHAT_BYTES + 1)).is_err(),
        "chat exceeding MAX_CHAT_BYTES must be rejected"
    );
    Ok(())
}

#[test]
fn chat_log_folds_snapshot_dedupes_and_caps_history() {
    let mut log = ChatLog::default();
    let snapshot = json!({
        "type": "snapshot",
        "snapshot": {
            "participants": [
                { "id": 7, "name": "Alice" }
            ],
            "events": [
                { "sequence": 1, "kind": "chat", "participant_id": 7, "payload": { "text": "hi\x07there" } },
                { "sequence": 2, "kind": "noop", "participant_id": 7, "payload": { "text": "ignored" } },
                { "sequence": 3, "kind": "chat", "participant_id": 99, "payload": { "text": "from unknown id" } }
            ]
        }
    });
    assert!(log.fold(&snapshot));
    assert_eq!(
        log.lines(),
        vec![
            ChatLine {
                sequence: 1,
                who: "Alice".to_owned(),
                text: "hi there".to_owned(),
            },
            ChatLine {
                sequence: 3,
                who: "#99".to_owned(),
                text: "from unknown id".to_owned(),
            },
        ]
    );

    // Duplicate or stale sequence is ignored.
    let stale = json!({
        "type": "event",
        "event": { "sequence": 3, "kind": "chat", "participant_id": 7, "payload": { "text": "dup" } }
    });
    assert!(!log.fold(&stale));

    // Missing participant_id falls back to "someone".
    let anon = json!({
        "type": "event",
        "event": { "sequence": 4, "kind": "chat", "payload": { "text": "anon msg" } }
    });
    assert!(log.fold(&anon));
    assert_eq!(
        log.lines().last(),
        Some(&ChatLine {
            sequence: 4,
            who: "someone".to_owned(),
            text: "anon msg".to_owned(),
        })
    );

    // Flood beyond MAX_CHAT_LINES retains only the newest window.
    for seq in 5..=(5 + MAX_CHAT_LINES as u64 + 10) {
        let ev = json!({
            "type": "event",
            "event": {
                "sequence": seq,
                "kind": "chat",
                "participant_id": 7,
                "payload": { "text": format!("msg-{seq}") }
            }
        });
        assert!(log.fold(&ev));
    }
    let lines = log.lines();
    assert_eq!(lines.len(), MAX_CHAT_LINES);
    assert_eq!(lines.last().map(|l| l.sequence), Some(5 + MAX_CHAT_LINES as u64 + 10));
}

#[test]
fn documents_and_document_frames_validate_inputs() -> Result<()> {
    let blank_opts = documents_frame("cap-token", Some(" "), Some(""))?;
    assert_eq!(blank_opts["type"], "documents");
    assert_eq!(blank_opts["capability"], "cap-token");
    assert!(blank_opts.get("prefix").is_none());
    assert!(blank_opts.get("after").is_none());

    let with_opts = documents_frame("cap-token", Some("notes/"), Some("notes/a.md"))?;
    assert_eq!(with_opts["prefix"], "notes/");
    assert_eq!(with_opts["after"], "notes/a.md");

    ensure!(
        documents_frame("cap-token", Some("bad\nname"), None).is_err(),
        "control char in prefix must be rejected"
    );
    ensure!(
        documents_frame("cap-token", None, Some(&"x".repeat(MAX_NAME_BYTES + 1))).is_err(),
        "overlong cursor must be rejected"
    );

    let read = document_frame("cap-token", "notes/readme.md")?;
    assert_eq!(read["type"], "document");
    assert_eq!(read["capability"], "cap-token");
    assert_eq!(read["name"], "notes/readme.md");

    ensure!(document_frame("cap-token", " ").is_err(), "blank name must be rejected");
    ensure!(document_frame("cap-token", "a\x00b").is_err(), "control char name must be rejected");
    ensure!(
        document_frame("cap-token", &"n".repeat(MAX_NAME_BYTES + 1)).is_err(),
        "overlong document name must be rejected"
    );
    Ok(())
}

#[test]
fn documents_page_filters_invalid_and_caps_count() -> Result<()> {
    let mut raw_names = vec![
        json!(""),
        json!("bad\x07name"),
        json!("z".repeat(MAX_NAME_BYTES + 1)),
    ];
    for idx in 0..(MAX_DOCUMENT_NAMES + 5) {
        raw_names.push(json!(format!("doc-{idx:04}.md")));
    }
    let frame = json!({
        "type": "documents",
        "names": raw_names,
        "next_after": "doc-0199.md"
    });
    let page = documents_page(&frame, Some("doc-"))?;
    assert_eq!(page.prefix.as_deref(), Some("doc-"));
    assert_eq!(page.names.len(), MAX_DOCUMENT_NAMES);
    assert_eq!(page.hidden, 3);
    assert_eq!(page.next_after.as_deref(), Some("doc-0199.md"));
    Ok(())
}

#[test]
fn document_text_sanitizes_and_truncates_large_bodies() -> Result<()> {
    let small_frame = json!({
        "type": "document",
        "name": "guide\x07.md",
        "size": 16,
        "text": "line1\r\n\tline2\x07!"
    });
    let small = document_text(&small_frame)?;
    assert_eq!(small.name, "guide.md");
    assert_eq!(small.size, 16);
    assert_eq!(small.text, "line1\n\tline2 !");
    assert!(!small.cut);

    let big_body = "x".repeat(MAX_DOCUMENT_CHARS + 32);
    let big_frame = json!({
        "type": "document",
        "name": "large.txt",
        "size": big_body.len(),
        "text": big_body
    });
    let big = document_text(&big_frame)?;
    assert_eq!(big.text.chars().count(), MAX_DOCUMENT_CHARS);
    assert!(big.cut);
    Ok(())
}
