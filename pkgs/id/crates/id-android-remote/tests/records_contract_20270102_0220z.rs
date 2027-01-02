//! Contract tests for `id_android_remote::records` (developing-today/code#30665).
//!
//! Verifies `records_frame` trimming, blank omission, byte-length and
//! control-character bounds, `records_page` lexicographic sorting, control
//! sanitization, row/char truncation, and `parse_session_update` routing.

use anyhow::Result;
use id_android_remote::records::{
    MAX_PREFIX_BYTES, MAX_RECORD_ROWS, RecordRow, records_frame, records_page,
};
use id_android_remote::{
    RemoteInputRefusal, RemoteSessionUpdate, check_client_frame, parse_session_update,
};
use serde_json::{Map, Value, json};

#[test]
fn records_frame_trims_omits_blanks_and_enforces_byte_and_control_bounds() -> Result<()> {
    let bare = records_frame("cap-token", Some("   "), None)?;
    assert_eq!(check_client_frame(&bare)?, "records");
    assert_eq!(bare, json!({"type": "records", "capability": "cap-token"}));

    let exact_prefix = "p".repeat(MAX_PREFIX_BYTES);
    let exact_after = "a".repeat(MAX_PREFIX_BYTES);
    let full = records_frame(
        "cap-token",
        Some(&format!("  {exact_prefix}  ")),
        Some(&format!("  {exact_after}  ")),
    )?;
    assert_eq!(check_client_frame(&full)?, "records");
    assert_eq!(full["prefix"], exact_prefix);
    assert_eq!(full["after"], exact_after);

    let too_long = "x".repeat(MAX_PREFIX_BYTES + 1);
    for bad in [
        "line\nbreak",
        "tab\there",
        "cr\rhere",
        "nul\0byte",
        &too_long,
    ] {
        assert!(
            records_frame("cap-token", Some(bad), None).is_err(),
            "expected error for prefix {bad:?}"
        );
        assert!(
            records_frame("cap-token", None, Some(bad)).is_err(),
            "expected error for after {bad:?}"
        );
    }
    Ok(())
}

#[test]
fn records_page_sorts_keys_sanitizes_controls_and_bounds_rows() -> Result<()> {
    let reply = json!({
        "type": "records",
        "sequence": 42,
        "next_after": "z/next",
        "records": {
            "z/key": true,
            "a/key": "hello\u{1b}[31mworld",
            "m/obj": {"count": 3},
            "b\tkey": "x".repeat(250),
        },
    });
    let page = records_page(&reply, Some("  a/  "))?;
    assert_eq!(page.sequence, 42);
    assert_eq!(page.prefix.as_deref(), Some("a/"));
    assert_eq!(page.next_after.as_deref(), Some("z/next"));
    assert_eq!(page.hidden, 0);
    assert_eq!(page.rows.len(), 4);

    assert_eq!(
        page.rows[0],
        RecordRow {
            key: "a/key".to_owned(),
            value: "hello [31mworld".to_owned(),
        }
    );
    assert_eq!(page.rows[1].key, "b key");
    assert!(page.rows[1].value.ends_with('…'));
    assert_eq!(page.rows[1].value.chars().count(), 201);
    assert_eq!(
        page.rows[2],
        RecordRow {
            key: "m/obj".to_owned(),
            value: "{\"count\":3}".to_owned(),
        }
    );
    assert_eq!(
        page.rows[3],
        RecordRow {
            key: "z/key".to_owned(),
            value: "true".to_owned(),
        }
    );

    let mut big_map = Map::new();
    for i in 0..(MAX_RECORD_ROWS + 7) {
        big_map.insert(format!("k{i:04}"), Value::from(i as u64));
    }
    let big_reply = json!({
        "type": "records",
        "sequence": 99,
        "records": Value::Object(big_map),
    });
    let bounded = records_page(&big_reply, Some("   "))?;
    assert_eq!(bounded.prefix, None);
    assert_eq!(bounded.rows.len(), MAX_RECORD_ROWS);
    assert_eq!(bounded.hidden, 7);
    assert_eq!(bounded.next_after, None);
    Ok(())
}

#[test]
fn records_page_errors_and_session_update_routing() -> Result<()> {
    assert!(records_page(&json!({"type": "records", "records": {}}), None).is_err());
    assert!(
        records_page(
            &json!({"type": "records", "sequence": -1, "records": {}}),
            None
        )
        .is_err()
    );
    assert!(
        records_page(
            &json!({"type": "records", "sequence": 1, "records": []}),
            None
        )
        .is_err()
    );

    let valid = json!({
        "type": "records",
        "sequence": 5,
        "records": {"k": "v"},
    });
    assert_eq!(
        parse_session_update(&valid)?,
        Some(RemoteSessionUpdate::Records(valid))
    );

    let refused = json!({
        "type": "error",
        "code": "records_fetch_failed",
        "message": "temporary read refusal",
    });
    assert_eq!(
        parse_session_update(&refused)?,
        Some(RemoteSessionUpdate::InputRefused(RemoteInputRefusal {
            event: "records".to_owned(),
            reason: "records_fetch_failed".to_owned(),
        }))
    );
    Ok(())
}
