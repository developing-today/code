//! Contract tests for `id_android_remote::documents` (Refs #30953).
//!
//! Pins document viewer bounds (`MAX_DOCUMENT_NAMES`, `MAX_NAME_BYTES`,
//! `MAX_DOCUMENT_CHARS`), `documents_frame` / `document_frame` contract
//! checks, `documents_page` filtering, and `document_text` sanitization
//! and truncation.

use id_android_remote::documents::{
    MAX_DOCUMENT_CHARS, MAX_DOCUMENT_NAMES, MAX_NAME_BYTES, document_frame, document_text,
    documents_frame, documents_page,
};
use serde_json::json;

#[test]
fn documents_bounds_constants_contract() {
    assert_eq!(MAX_DOCUMENT_NAMES, 200);
    assert_eq!(MAX_NAME_BYTES, 256);
    assert_eq!(MAX_DOCUMENT_CHARS, 64 * 1024);
}

#[test]
fn documents_and_document_frame_validation() {
    let list = documents_frame("cap", Some("  notes/  "), Some("  notes/a.md  "));
    assert!(list.is_ok());
    if let Ok(frame) = list {
        assert_eq!(frame["type"], "documents");
        assert_eq!(frame["prefix"], "notes/");
        assert_eq!(frame["after"], "notes/a.md");
    }

    let read = document_frame("cap", "  README.md  ");
    assert!(read.is_ok());
    if let Ok(frame) = read {
        assert_eq!(frame["type"], "document");
        assert_eq!(frame["name"], "README.md");
    }

    assert!(document_frame("cap", "   ").is_err());
    assert!(document_frame("cap", "a\nb").is_err());
    assert!(document_frame("cap", &"a".repeat(MAX_NAME_BYTES + 1)).is_err());
    assert!(documents_frame("cap", Some("bad\tprefix"), None).is_err());
}

#[test]
fn documents_page_hides_unsendable_names_and_caps_page_size() {
    let mut names = vec![
        "good.md".to_owned(),
        "  ".to_owned(),
        "bad\nname.md".to_owned(),
    ];
    for i in 0..MAX_DOCUMENT_NAMES {
        names.push(format!("doc-{i:03}.md"));
    }
    let reply = json!({
        "names": names,
        "next_after": "doc-199.md",
    });
    let page = documents_page(&reply, Some("  doc-  "));
    assert!(page.is_ok());
    if let Ok(page) = page {
        assert_eq!(page.prefix.as_deref(), Some("doc-"));
        assert_eq!(page.names.len(), MAX_DOCUMENT_NAMES);
        assert_eq!(page.hidden, 3);
        assert_eq!(page.next_after.as_deref(), Some("doc-199.md"));
    }
    assert!(documents_page(&json!({}), None).is_err());
}

#[test]
fn document_text_sanitizes_controls_and_truncates_at_limit() {
    let reply = json!({
        "name": "guide\u{0007}.md",
        "size": 12,
        "text": "a\r\nb\tc\u{0007}d",
    });
    let doc = document_text(&reply);
    assert!(doc.is_ok());
    if let Ok(doc) = doc {
        assert_eq!(doc.name, "guide.md");
        assert_eq!(doc.size, 12);
        assert_eq!(doc.text, "a\nb\tc d");
        assert!(!doc.cut);
    }

    let oversized = "x".repeat(MAX_DOCUMENT_CHARS + 5);
    let cut_doc = document_text(&json!({
        "name": "big.md",
        "size": oversized.len(),
        "text": oversized,
    }));
    assert!(cut_doc.is_ok());
    if let Ok(doc) = cut_doc {
        assert_eq!(doc.text.chars().count(), MAX_DOCUMENT_CHARS);
        assert!(doc.cut);
    }
}
