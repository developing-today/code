//! Integration tests for `id_android_remote::documents` (Refs #30953).
//!
//! Verifies `documents_frame` and `document_frame` trimming and length bounds,
//! `documents_page` sendability filtering and pagination limits, and
//! `document_text` control-character sanitization, truncation, and errors.

use id_android_remote::documents::{
    MAX_DOCUMENT_CHARS, MAX_DOCUMENT_NAMES, MAX_NAME_BYTES, document_frame, document_text,
    documents_frame, documents_page,
};
use serde_json::json;

#[test]
fn documents_frame_trims_valid_bounds_and_rejects_oversized_or_control_inputs() {
    let exact_name = "a".repeat(MAX_NAME_BYTES);
    match documents_frame("cap.docs", Some(exact_name.as_str()), Some("  cursor.md  ")) {
        Ok(frame) => {
            assert_eq!(frame["type"], json!("documents"));
            assert_eq!(frame["capability"], json!("cap.docs"));
            assert_eq!(frame["prefix"], json!(exact_name));
            assert_eq!(frame["after"], json!("cursor.md"));
        }
        Err(err) => assert!(false, "exact MAX_NAME_BYTES prefix should succeed: {err}"),
    }

    // Blank prefix/after are omitted from the frame.
    match documents_frame("cap.docs", Some("   "), Some("\t ")) {
        Ok(frame) => {
            assert_eq!(
                frame,
                json!({"type": "documents", "capability": "cap.docs"})
            );
        }
        Err(err) => assert!(false, "blank optional fields should succeed: {err}"),
    }

    let overlong = "x".repeat(MAX_NAME_BYTES + 1);
    assert!(documents_frame("cap.docs", Some(&overlong), None).is_err());
    assert!(documents_frame("cap.docs", None, Some(&overlong)).is_err());
    assert!(documents_frame("cap.docs", Some("bad\x07prefix"), None).is_err());
    assert!(documents_frame("cap.docs", None, Some("bad\ncursor")).is_err());
}

#[test]
fn document_frame_enforces_non_blank_single_line_name_bounds() {
    let exact = "b".repeat(MAX_NAME_BYTES);
    match document_frame("cap.docs", &format!("  {exact}  ")) {
        Ok(frame) => {
            assert_eq!(
                frame,
                json!({"type": "document", "capability": "cap.docs", "name": exact})
            );
        }
        Err(err) => assert!(false, "exact MAX_NAME_BYTES name should succeed: {err}"),
    }

    assert!(document_frame("cap.docs", "").is_err());
    assert!(document_frame("cap.docs", "   ").is_err());
    assert!(document_frame("cap.docs", "line1\nline2.md").is_err());
    assert!(document_frame("cap.docs", &"z".repeat(MAX_NAME_BYTES + 1)).is_err());
}

#[test]
fn documents_page_filters_unsendable_names_and_caps_at_max_document_names() {
    let overlong = "q".repeat(MAX_NAME_BYTES + 1);
    let mut names = vec![
        json!("readme.md"),
        json!("   "),
        json!("ctrl\x00name.md"),
        json!(overlong),
    ];
    for idx in 0..MAX_DOCUMENT_NAMES {
        names.push(json!(format!("doc-{idx:03}.md")));
    }

    let reply = json!({
        "type": "documents",
        "names": names,
        "next_after": "doc-199.md"
    });

    match documents_page(&reply, Some("  doc-  ")) {
        Ok(page) => {
            assert_eq!(page.prefix.as_deref(), Some("doc-"));
            assert_eq!(page.names.len(), MAX_DOCUMENT_NAMES);
            assert_eq!(page.names[0], "readme.md");
            // 3 unsendable + 1 valid entry past MAX_DOCUMENT_NAMES = 4 hidden.
            assert_eq!(page.hidden, 4);
            assert_eq!(page.next_after.as_deref(), Some("doc-199.md"));
        }
        Err(err) => assert!(false, "documents_page failed: {err}"),
    }

    // Non-string entry in names array fails.
    let bad_entry = json!({"type": "documents", "names": ["ok.md", 123]});
    assert!(documents_page(&bad_entry, None).is_err());
}

#[test]
fn document_text_sanitizes_control_chars_strips_cr_and_truncates_at_limit() {
    let reply = json!({
        "type": "document",
        "name": "guide\x07.md",
        "size": 24,
        "text": "line1\r\n\tcol\x07end"
    });

    match document_text(&reply) {
        Ok(doc) => {
            assert_eq!(doc.name, "guide.md");
            assert_eq!(doc.size, 24);
            assert_eq!(doc.text, "line1\n\tcol end");
            assert!(!doc.cut);
        }
        Err(err) => assert!(false, "document_text failed: {err}"),
    }

    // Exactly MAX_DOCUMENT_CHARS is not cut; one extra char triggers cut=true.
    let exact_text = "a".repeat(MAX_DOCUMENT_CHARS);
    match document_text(&json!({
        "type": "document",
        "name": "exact.txt",
        "size": MAX_DOCUMENT_CHARS as u64,
        "text": exact_text
    })) {
        Ok(doc) => {
            assert_eq!(doc.text.chars().count(), MAX_DOCUMENT_CHARS);
            assert!(!doc.cut);
        }
        Err(err) => assert!(false, "exact MAX_DOCUMENT_CHARS failed: {err}"),
    }

    let over_text = "a".repeat(MAX_DOCUMENT_CHARS + 5);
    match document_text(&json!({
        "type": "document",
        "name": "over.txt",
        "size": (MAX_DOCUMENT_CHARS + 5) as u64,
        "text": over_text
    })) {
        Ok(doc) => {
            assert_eq!(doc.text.chars().count(), MAX_DOCUMENT_CHARS);
            assert!(doc.cut);
        }
        Err(err) => assert!(false, "over MAX_DOCUMENT_CHARS failed: {err}"),
    }
}

#[test]
fn document_text_rejects_missing_required_fields() {
    assert!(document_text(&json!({"size": 1, "text": "x"})).is_err());
    assert!(document_text(&json!({"name": "a.txt", "text": "x"})).is_err());
    assert!(document_text(&json!({"name": "a.txt", "size": -1, "text": "x"})).is_err());
    assert!(document_text(&json!({"name": "a.txt", "size": 1})).is_err());
}
