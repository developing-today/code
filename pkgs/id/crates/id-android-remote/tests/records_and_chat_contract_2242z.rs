//! Contract tests for Android records pagination and world chat log folding.
//!
//! Covers `id_android_remote::records` (#30665) and `id_android_remote::chat` (#30232)
//! without requiring JNI or a live Iroh session.

use id_android_remote::chat::{ChatLine, ChatLog, MAX_CHAT_BYTES, MAX_CHAT_LINES, chat_frame};
use id_android_remote::records::{
    MAX_PREFIX_BYTES, MAX_RECORD_ROWS, RecordRow, records_frame, records_page,
};
use serde_json::{Map, Value, json};

#[test]
fn records_frame_trims_optional_fields_and_rejects_invalid_inputs() {
    let base = records_frame("cap-read", Some("  "), None);
    assert!(base.is_ok());
    if let Ok(val) = base {
        assert_eq!(val, json!({ "type": "records", "capability": "cap-read" }));
    }

    let scoped = records_frame("cap-read", Some(" app/ "), Some(" app/k1 "));
    assert!(scoped.is_ok());
    if let Ok(val) = scoped {
        assert_eq!(val["type"], "records");
        assert_eq!(val["prefix"], "app/");
        assert_eq!(val["after"], "app/k1");
    }

    assert!(records_frame("cap-read", Some("bad\nprefix"), None).is_err());
    assert!(records_frame("cap-read", None, Some("bad\tcursor")).is_err());
    let oversized = "k".repeat(MAX_PREFIX_BYTES + 1);
    assert!(records_frame("cap-read", Some(&oversized), None).is_err());
}

#[test]
fn records_page_sorts_sanitizes_truncates_and_caps_rows() {
    let long_value = "v".repeat(210);
    let reply = json!({
        "sequence": 42,
        "records": {
            "b/num": 123,
            "a/text": format!("hi\nthere"),
            "c/long": long_value
        },
        "next_after": "c/long"
    });

    let page = records_page(&reply, Some("  "));
    assert!(page.is_ok());
    if let Ok(page) = page {
        assert_eq!(page.sequence, 42);
        assert_eq!(page.prefix, None);
        assert_eq!(page.hidden, 0);
        assert_eq!(page.next_after.as_deref(), Some("c/long"));
        assert_eq!(page.rows.len(), 3);
        assert_eq!(
            page.rows[0],
            RecordRow {
                key: "a/text".to_owned(),
                value: "hi there".to_owned(),
            }
        );
        assert_eq!(
            page.rows[1],
            RecordRow {
                key: "b/num".to_owned(),
                value: "123".to_owned(),
            }
        );
        assert_eq!(page.rows[2].key, "c/long");
        assert!(page.rows[2].value.ends_with('…'));
        assert_eq!(page.rows[2].value.chars().count(), 201);
    }

    let mut many = Map::new();
    for idx in 0..(MAX_RECORD_ROWS + 7) {
        many.insert(format!("k/{idx:04}"), Value::String("ok".to_owned()));
    }
    let capped_reply = json!({ "sequence": 99, "records": Value::Object(many) });
    let capped = records_page(&capped_reply, Some("k/"));
    assert!(capped.is_ok());
    if let Ok(page) = capped {
        assert_eq!(page.prefix.as_deref(), Some("k/"));
        assert_eq!(page.rows.len(), MAX_RECORD_ROWS);
        assert_eq!(page.hidden, 7);
    }

    assert!(records_page(&json!({ "records": {} }), None).is_err());
    assert!(records_page(&json!({ "sequence": 1, "records": [] }), None).is_err());
}

#[test]
fn chat_frame_trims_and_enforces_single_line_and_byte_limits() {
    let ok = chat_frame("  hello roc  ");
    assert!(ok.is_ok());
    if let Ok(val) = ok {
        assert_eq!(val, json!({ "type": "chat", "text": "hello roc" }));
    }

    assert!(chat_frame("   ").is_err());
    assert!(chat_frame("line1\nline2").is_err());
    let too_big = "x".repeat(MAX_CHAT_BYTES + 1);
    assert!(chat_frame(&too_big).is_err());
}

#[test]
fn chat_log_folds_snapshots_deduplicates_and_caps_ring_buffer() {
    let mut log = ChatLog::default();
    let snapshot = json!({
        "type": "snapshot",
        "snapshot": {
            "participants": [
                { "id": 1, "display_name": "Alice" }
            ],
            "events": [
                {
                    "sequence": 10,
                    "participant_id": 1,
                    "kind": { "kind": "chat", "data": "welcome\tall" }
                },
                {
                    "sequence": 11,
                    "participant_id": 9,
                    "kind": { "kind": "chat", "data": "joined late" }
                }
            ]
        }
    });
    assert!(log.fold(&snapshot));
    assert_eq!(
        log.lines(),
        vec![
            ChatLine {
                sequence: 10,
                who: "Alice".to_owned(),
                text: "welcome all".to_owned(),
            },
            ChatLine {
                sequence: 11,
                who: "#9".to_owned(),
                text: "joined late".to_owned(),
            },
        ]
    );

    let duplicate = json!({
        "type": "event",
        "event": {
            "sequence": 11,
            "participant_id": 9,
            "kind": { "kind": "chat", "data": "duplicate" }
        }
    });
    assert!(!log.fold(&duplicate));

    let non_chat = json!({
        "type": "event",
        "event": {
            "sequence": 12,
            "participant_id": 1,
            "kind": { "kind": "state", "data": "ignored" }
        }
    });
    assert!(!log.fold(&non_chat));

    let anon = json!({
        "type": "event",
        "event": {
            "sequence": 13,
            "kind": { "kind": "chat", "data": "anonymous hi" }
        }
    });
    assert!(log.fold(&anon));
    assert_eq!(log.lines().last().map(|l| l.who.as_str()), Some("someone"));

    for seq in 20..(20 + MAX_CHAT_LINES as u64 + 5) {
        let ev = json!({
            "type": "event",
            "event": {
                "sequence": seq,
                "participant_id": 1,
                "kind": { "kind": "chat", "data": format!("msg-{seq}") }
            }
        });
        assert!(log.fold(&ev));
    }
    let lines = log.lines();
    assert_eq!(lines.len(), MAX_CHAT_LINES);
    assert_eq!(
        lines.last().map(|l| l.sequence),
        Some(20 + MAX_CHAT_LINES as u64 + 4)
    );

    let rejoin_empty = json!({
        "type": "snapshot",
        "snapshot": { "participants": [], "events": [] }
    });
    assert!(log.fold(&rejoin_empty));
    assert!(log.lines().is_empty());
}
