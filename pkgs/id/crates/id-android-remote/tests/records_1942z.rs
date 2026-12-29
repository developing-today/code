#![allow(missing_docs)]

use anyhow::Result;
use id_android_remote::records::{
    MAX_PREFIX_BYTES, MAX_RECORD_ROWS, RecordRow, records_frame, records_page,
};
use serde_json::{Map, Value, json};

#[test]
fn records_frame_trims_omits_blanks_and_enforces_limits() -> Result<()> {
    let plain = records_frame("world.records", Some("   "), None)?;
    assert_eq!(
        plain,
        json!({"type": "records", "capability": "world.records"})
    );

    let scoped = records_frame("world.records", Some(" user/ "), Some(" user/10 "))?;
    assert_eq!(
        scoped,
        json!({
            "type": "records",
            "capability": "world.records",
            "prefix": "user/",
            "after": "user/10",
        })
    );

    // Exact MAX_PREFIX_BYTES is accepted; +1 byte or control char is rejected.
    let exact = "k".repeat(MAX_PREFIX_BYTES);
    assert!(records_frame("world.records", Some(&exact), None).is_ok());
    assert!(
        records_frame(
            "world.records",
            Some(&"k".repeat(MAX_PREFIX_BYTES + 1)),
            None
        )
        .is_err()
    );
    assert!(
        records_frame(
            "world.records",
            None,
            Some(&"c".repeat(MAX_PREFIX_BYTES + 1))
        )
        .is_err()
    );
    assert!(records_frame("world.records", Some("a\nb"), None).is_err());
    assert!(records_frame("world.records", None, Some("a\tb")).is_err());
    Ok(())
}

#[test]
fn records_page_sorts_keys_formats_values_and_sanitizes_controls() -> Result<()> {
    let reply = json!({
        "type": "records",
        "sequence": 42,
        "next_after": "z/last",
        "records": {
            "b": {"nested": [1, true]},
            "a": "hello\u{001b}[31m\nworld",
            "c": 99,
        },
    });
    let page = records_page(&reply, Some("  pref/  "))?;
    assert_eq!(page.sequence, 42);
    assert_eq!(page.prefix.as_deref(), Some("pref/"));
    assert_eq!(page.next_after.as_deref(), Some("z/last"));
    assert_eq!(page.hidden, 0);
    assert_eq!(
        page.rows,
        vec![
            RecordRow {
                key: "a".to_owned(),
                value: "hello [31m world".to_owned(),
            },
            RecordRow {
                key: "b".to_owned(),
                value: "{\"nested\":[1,true]}".to_owned(),
            },
            RecordRow {
                key: "c".to_owned(),
                value: "99".to_owned(),
            },
        ]
    );
    Ok(())
}

#[test]
fn records_page_bounds_rows_truncates_values_and_rejects_missing_fields() -> Result<()> {
    let entries: Map<String, Value> = (0..MAX_RECORD_ROWS + 7)
        .map(|i| (format!("rec-{i:04}"), json!("v".repeat(250))))
        .collect();
    let reply = json!({
        "type": "records",
        "sequence": 5,
        "records": entries,
    });
    let page = records_page(&reply, Some("   "))?;
    assert_eq!(page.prefix, None);
    assert_eq!(page.next_after, None);
    assert_eq!(page.rows.len(), MAX_RECORD_ROWS);
    assert_eq!(page.hidden, 7);
    assert_eq!(page.rows[0].value.chars().count(), 201);
    assert!(page.rows[0].value.ends_with('…'));

    assert!(records_page(&json!({"type": "records", "records": {}}), None).is_err());
    assert!(records_page(&json!({"type": "records", "sequence": 1}), None).is_err());
    Ok(())
}
