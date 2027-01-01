//! Additive integration tests for `id_android_remote::records` (#30665)
//! and `id_android_remote::documents` (#30953), Refs #1831.

use anyhow::Result;
use id_android_remote::documents::{
    MAX_DOCUMENT_CHARS, MAX_DOCUMENT_NAMES, MAX_NAME_BYTES, document_frame, document_text,
    documents_frame, documents_page,
};
use id_android_remote::records::{MAX_PREFIX_BYTES, MAX_RECORD_ROWS, records_frame, records_page};
use serde_json::{Map, Value, json};

#[test]
fn records_frame_trims_optional_fields_and_enforces_bounds() -> Result<()> {
    let bare = records_frame("cap-1", Some("   "), Some("\t  "))?;
    assert_eq!(bare, json!({"type": "records", "capability": "cap-1"}));

    let exact_prefix = "k".repeat(MAX_PREFIX_BYTES);
    let exact_after = "a".repeat(MAX_PREFIX_BYTES);
    let bounded = records_frame("cap-1", Some(&exact_prefix), Some(&exact_after))?;
    assert_eq!(bounded["prefix"], Value::String(exact_prefix));
    assert_eq!(bounded["after"], Value::String(exact_after));

    let trimmed = records_frame("cap-1", Some("  ns/  "), Some("  ns/01  "))?;
    assert_eq!(trimmed["prefix"], json!("ns/"));
    assert_eq!(trimmed["after"], json!("ns/01"));

    let too_long = "p".repeat(MAX_PREFIX_BYTES + 1);
    assert!(records_frame("cap-1", Some(&too_long), None).is_err());
    assert!(records_frame("cap-1", None, Some(&too_long)).is_err());
    assert!(records_frame("cap-1", Some("a\nb"), None).is_err());
    assert!(records_frame("cap-1", None, Some("a\tb")).is_err());
    assert!(records_frame("cap-1", Some("a\x00b"), None).is_err());
    Ok(())
}

#[test]
fn records_page_sorts_cleans_truncates_and_bounds_rows() -> Result<()> {
    let exact_200 = "x".repeat(200);
    let over_200 = "y".repeat(201);
    let reply = json!({
        "type": "records",
        "sequence": 42,
        "next_after": "z/next",
        "records": {
            "z/over": over_200,
            "a/exact": exact_200,
            "m/obj": {"n": 2, "ok": true},
            "b/ctrl\x1bkey": "line1\nline2\t\x07end",
        },
    });

    let page = records_page(&reply, Some("  m/  "))?;
    assert_eq!(page.sequence, 42);
    assert_eq!(page.prefix.as_deref(), Some("m/"));
    assert_eq!(page.next_after.as_deref(), Some("z/next"));
    assert_eq!(page.hidden, 0);
    assert_eq!(page.rows.len(), 4);

    assert_eq!(page.rows[0].key, "a/exact");
    assert_eq!(page.rows[0].value, "x".repeat(200));
    assert!(!page.rows[0].value.ends_with('…'));

    assert_eq!(page.rows[1].key, "b/ctrl key");
    assert_eq!(page.rows[1].value, "line1 line2  end");

    assert_eq!(page.rows[2].key, "m/obj");
    assert_eq!(page.rows[2].value, "{\"n\":2,\"ok\":true}");

    assert_eq!(page.rows[3].key, "z/over");
    assert_eq!(page.rows[3].value.chars().count(), 201);
    assert!(page.rows[3].value.ends_with('…'));

    let page_no_opt = records_page(
        &json!({"type": "records", "sequence": 0, "records": {}}),
        Some("   "),
    )?;
    let serialized = serde_json::to_value(&page_no_opt)?;
    assert!(serialized.get("prefix").is_none());
    assert!(serialized.get("next_after").is_none());
    assert_eq!(page_no_opt.hidden, 0);
    Ok(())
}

#[test]
fn records_page_reports_hidden_overflow_and_rejects_malformed_frames() -> Result<()> {
    let mut records = Map::new();
    for i in 0..(MAX_RECORD_ROWS + 7) {
        records.insert(format!("rec/{i:04}"), Value::String(format!("v{i}")));
    }
    let page = records_page(
        &json!({"type": "records", "sequence": 9, "records": records}),
        None,
    )?;
    assert_eq!(page.rows.len(), MAX_RECORD_ROWS);
    assert_eq!(page.hidden, 7);
    assert_eq!(page.rows[0].key, "rec/0000");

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
    Ok(())
}

#[test]
fn documents_and_document_frames_validate_inputs() -> Result<()> {
    let list_bare = documents_frame("cap-2", Some(""), Some("  "))?;
    assert_eq!(
        list_bare,
        json!({"type": "documents", "capability": "cap-2"})
    );

    let list_paged = documents_frame("cap-2", Some(" notes/ "), Some(" notes/a.md "))?;
    assert_eq!(list_paged["prefix"], json!("notes/"));
    assert_eq!(list_paged["after"], json!("notes/a.md"));

    let max_name = "d".repeat(MAX_NAME_BYTES);
    let read_exact = document_frame("cap-2", &max_name)?;
    assert_eq!(read_exact["type"], json!("document"));
    assert_eq!(read_exact["name"], Value::String(max_name));

    let too_long = "d".repeat(MAX_NAME_BYTES + 1);
    assert!(documents_frame("cap-2", Some(&too_long), None).is_err());
    assert!(documents_frame("cap-2", None, Some("a\nb")).is_err());
    assert!(document_frame("cap-2", "   ").is_err());
    assert!(document_frame("cap-2", "bad\nname.md").is_err());
    assert!(document_frame("cap-2", &too_long).is_err());
    Ok(())
}

#[test]
fn documents_page_filters_unsendable_names_and_caps_total() -> Result<()> {
    let too_long = "n".repeat(MAX_NAME_BYTES + 1);
    let mut names = vec![
        json!("readme.md"),
        json!("   "),
        json!("bad\x1b.txt"),
        json!(too_long),
        json!("guide.markdown"),
    ];
    for i in 0..MAX_DOCUMENT_NAMES {
        names.push(json!(format!("doc-{i:04}.txt")));
    }
    let reply = json!({
        "type": "documents",
        "names": names,
        "next_after": "doc-0199.txt",
    });

    let page = documents_page(&reply, Some("  "))?;
    assert_eq!(page.prefix, None);
    assert_eq!(page.next_after.as_deref(), Some("doc-0199.txt"));
    assert_eq!(page.names.len(), MAX_DOCUMENT_NAMES);
    assert_eq!(page.names[0], "readme.md");
    assert_eq!(page.names[1], "guide.markdown");
    // 3 unsendable + 2 overflow valid names beyond MAX_DOCUMENT_NAMES
    assert_eq!(page.hidden, 5);

    let serialized = serde_json::to_value(&page)?;
    assert!(serialized.get("prefix").is_none());
    assert_eq!(serialized["next_after"], json!("doc-0199.txt"));

    assert!(documents_page(&json!({"type": "documents"}), None).is_err());
    assert!(documents_page(&json!({"type": "documents", "names": [123]}), None).is_err());
    Ok(())
}

#[test]
fn document_text_sanitizes_control_chars_and_enforces_char_limit() -> Result<()> {
    let reply = json!({
        "type": "document",
        "name": "notes\x07/plan.md",
        "size": 128,
        "text": "line1\r\n\tindented\x1b[31m\x00ok",
    });
    let doc = document_text(&reply)?;
    assert_eq!(doc.name, "notes/plan.md");
    assert_eq!(doc.size, 128);
    assert_eq!(doc.text, "line1\n\tindented [31m ok");
    assert!(!doc.cut);

    // Exact MAX_DOCUMENT_CHARS with extra '\r' bytes that are dropped before counting.
    let mut exact_with_cr = String::with_capacity(MAX_DOCUMENT_CHARS + 4);
    exact_with_cr.push_str("\r\r");
    exact_with_cr.push_str(&"a".repeat(MAX_DOCUMENT_CHARS));
    exact_with_cr.push('\r');
    let exact_doc = document_text(&json!({
        "type": "document",
        "name": "exact.txt",
        "size": exact_with_cr.len() as u64,
        "text": exact_with_cr,
    }))?;
    assert_eq!(exact_doc.text.chars().count(), MAX_DOCUMENT_CHARS);
    assert!(!exact_doc.cut);

    let over_text = "b".repeat(MAX_DOCUMENT_CHARS + 1);
    let cut_doc = document_text(&json!({
        "type": "document",
        "name": "over.txt",
        "size": over_text.len() as u64,
        "text": over_text,
    }))?;
    assert_eq!(cut_doc.text.chars().count(), MAX_DOCUMENT_CHARS);
    assert!(cut_doc.cut);

    assert!(document_text(&json!({"size": 1, "text": "hi"})).is_err());
    assert!(document_text(&json!({"name": "a.txt", "text": "hi"})).is_err());
    assert!(document_text(&json!({"name": "a.txt", "size": 1})).is_err());
    Ok(())
}
