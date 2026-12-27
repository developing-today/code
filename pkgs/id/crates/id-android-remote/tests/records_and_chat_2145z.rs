//! Contract tests for Android shell structured record paging and world chat log.
//!
//! Exercises `id_android_remote::records` (`#30665`) and
//! `id_android_remote::chat` (`#30232`) locally without a live world host.

use id_android_remote::chat::{ChatLog, MAX_CHAT_BYTES, MAX_CHAT_LINES, chat_frame};
use id_android_remote::records::{
    MAX_PREFIX_BYTES, MAX_RECORD_ROWS, RecordRow, records_frame, records_page,
};
use serde_json::{Map, Value, json};

#[test]
fn records_frame_and_page_sort_keys_format_values_and_cap_rows() -> Result<(), String> {
    let bare = records_frame("cap-r", Some("  "), None)
        .map_err(|err| format!("records_frame bare failed: {err}"))?;
    assert_eq!(bare, json!({"type": "records", "capability": "cap-r"}));

    let filtered = records_frame("cap-r", Some(" user/ "), Some("user/a"))
        .map_err(|err| format!("records_frame filtered failed: {err}"))?;
    assert_eq!(
        filtered,
        json!({
            "type": "records",
            "capability": "cap-r",
            "prefix": "user/",
            "after": "user/a"
        })
    );

    assert!(records_frame("cap-r", Some("bad\nprefix"), None).is_err());
    let oversized = "k".repeat(MAX_PREFIX_BYTES + 1);
    assert!(records_frame("cap-r", Some(&oversized), None).is_err());

    let mut rec_map = Map::new();
    rec_map.insert("z_num".to_owned(), json!(42));
    rec_map.insert("a_str".to_owned(), json!("hello\tworld"));
    let page = records_page(
        &json!({"sequence": 7_u64, "records": rec_map, "next_after": "z_num"}),
        Some(" "),
    )
    .map_err(|err| format!("records_page failed: {err}"))?;

    assert_eq!(page.sequence, 7);
    assert_eq!(page.prefix, None);
    assert_eq!(page.hidden, 0);
    assert_eq!(page.next_after.as_deref(), Some("z_num"));
    assert_eq!(
        page.rows,
        vec![
            RecordRow {
                key: "a_str".to_owned(),
                value: "hello world".to_owned(),
            },
            RecordRow {
                key: "z_num".to_owned(),
                value: "42".to_owned(),
            },
        ]
    );

    let mut large = Map::new();
    for i in 0..(MAX_RECORD_ROWS + 5) {
        large.insert(format!("k{i:04}"), json!(i));
    }
    let capped = records_page(&json!({"sequence": 9_u64, "records": large}), None)
        .map_err(|err| format!("records_page capped failed: {err}"))?;
    assert_eq!(capped.rows.len(), MAX_RECORD_ROWS);
    assert_eq!(capped.hidden, 5);
    Ok(())
}

#[test]
fn chat_frame_validates_trimming_control_chars_and_byte_limit() -> Result<(), String> {
    let ok = chat_frame("  hello world  ").map_err(|err| format!("chat_frame failed: {err}"))?;
    assert_eq!(ok, json!({"type": "chat", "text": "hello world"}));

    assert!(chat_frame("   ").is_err());
    assert!(chat_frame("line1\nline2").is_err());
    let too_long = "m".repeat(MAX_CHAT_BYTES + 1);
    assert!(chat_frame(&too_long).is_err());
    Ok(())
}

#[test]
fn chat_log_folds_snapshots_deduplicates_sequences_and_caps_ring_buffer() {
    let mut log = ChatLog::default();
    let snap = json!({
        "type": "snapshot",
        "snapshot": {
            "participants": [
                {"id": 1, "display_name": "ada"},
                {"id": 2, "display_name": "bo"}
            ],
            "events": [
                {"sequence": 1, "participant_id": 1, "kind": {"kind": "join", "data": {}}},
                {"sequence": 2, "participant_id": 1, "kind": {"kind": "chat", "data": "first"}}
            ]
        }
    });
    assert!(log.fold(&snap));
    assert_eq!(log.lines().len(), 1);
    assert_eq!(log.lines()[0].who, "ada");
    assert_eq!(log.lines()[0].text, "first");

    let dup = json!({
        "type": "event",
        "event": {
            "sequence": 2,
            "participant_id": 1,
            "kind": {"kind": "chat", "data": "duplicate"}
        }
    });
    assert!(!log.fold(&dup));

    let unknown_sender = json!({
        "type": "event",
        "event": {
            "sequence": 3,
            "participant_id": 99,
            "kind": {"kind": "chat", "data": "hey\tthere"}
        }
    });
    assert!(log.fold(&unknown_sender));
    assert_eq!(log.lines().len(), 2);
    assert_eq!(log.lines()[1].who, "#99");
    assert_eq!(log.lines()[1].text, "hey there");

    for seq in 4..=(u64::try_from(MAX_CHAT_LINES).unwrap_or(50) + 10) {
        let ev: Value = json!({
            "type": "event",
            "event": {
                "sequence": seq,
                "participant_id": 2,
                "kind": {"kind": "chat", "data": format!("msg-{seq}")}
            }
        });
        assert!(log.fold(&ev));
    }
    assert_eq!(log.lines().len(), MAX_CHAT_LINES);
    assert_eq!(log.lines()[0].sequence, 12);

    let rejoin = json!({
        "type": "snapshot",
        "snapshot": {
            "participants": [{"id": 2, "display_name": "bo"}],
            "events": []
        }
    });
    assert!(log.fold(&rejoin));
    assert!(log.lines().is_empty());
}
