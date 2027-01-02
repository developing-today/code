#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for `id_android_remote::documents` frame building,
//! page filtering, and text sanitization (Refs #30953).

use id_android_remote::documents::{
    DocumentText, DocumentsPage, MAX_DOCUMENT_CHARS, MAX_DOCUMENT_NAMES, MAX_NAME_BYTES,
    document_frame, document_text, documents_frame, documents_page,
};
use serde_json::json;

#[test]
fn documents_frame_trims_filters_and_rejects_invalid_inputs() {
    let bare = documents_frame("cap-1", None, None).unwrap();
    assert_eq!(bare["type"], "documents");
    assert_eq!(bare["capability"], "cap-1");
    assert!(bare.get("prefix").is_none());
    assert!(bare.get("after").is_none());

    let blank_ignored = documents_frame("cap-1", Some("  \t  "), Some("")).unwrap();
    assert!(blank_ignored.get("prefix").is_none());
    assert!(blank_ignored.get("after").is_none());

    let filtered = documents_frame("cap-1", Some("  notes/  "), Some("  notes/a.md ")).unwrap();
    assert_eq!(filtered["prefix"], "notes/");
    assert_eq!(filtered["after"], "notes/a.md");

    let exact_max = "x".repeat(MAX_NAME_BYTES);
    assert!(documents_frame("cap-1", Some(&exact_max), None).is_ok());

    let over_max = "x".repeat(MAX_NAME_BYTES + 1);
    assert!(documents_frame("cap-1", Some(&over_max), None).is_err());
    assert!(documents_frame("cap-1", None, Some(&over_max)).is_err());

    assert!(documents_frame("cap-1", Some("notes/\n"), None).is_err());
    assert!(documents_frame("cap-1", None, Some("cursor\x00")).is_err());
}

#[test]
fn document_frame_requires_non_blank_single_line_bounded_name() {
    let frame = document_frame("cap-2", "  guide/intro.md  ").unwrap();
    assert_eq!(frame["type"], "document");
    assert_eq!(frame["capability"], "cap-2");
    assert_eq!(frame["name"], "guide/intro.md");

    let exact_max = "n".repeat(MAX_NAME_BYTES);
    assert!(document_frame("cap-2", &exact_max).is_ok());

    assert!(document_frame("cap-2", "").is_err());
    assert!(document_frame("cap-2", "   ").is_err());
    assert!(document_frame("cap-2", "a\tb.md").is_err());
    assert!(document_frame("cap-2", "a\nb.md").is_err());
    assert!(document_frame("cap-2", &"n".repeat(MAX_NAME_BYTES + 1)).is_err());
}

#[test]
fn documents_page_filters_unsendable_entries_and_caps_page_size() {
    assert!(documents_page(&json!({}), None).is_err());
    assert!(documents_page(&json!({"names": ["ok.md", 123]}), None).is_err());

    let mut raw_names = vec![
        json!(""),
        json!("   "),
        json!("bad\nname.md"),
        json!("a".repeat(MAX_NAME_BYTES + 1)),
    ];
    for i in 0..(MAX_DOCUMENT_NAMES + 7) {
        raw_names.push(json!(format!("doc-{i:03}.md")));
    }

    let reply = json!({
        "names": raw_names,
        "next_after": "doc-206.md"
    });
    let page: DocumentsPage = documents_page(&reply, Some("  doc-  ")).unwrap();
    assert_eq!(page.prefix.as_deref(), Some("doc-"));
    assert_eq!(page.names.len(), MAX_DOCUMENT_NAMES);
    assert_eq!(page.names.first().map(String::as_str), Some("doc-000.md"));
    assert_eq!(
        page.names.last().map(String::as_str),
        Some("doc-199.md")
    );
    // 4 unsendable + 7 overflow beyond MAX_DOCUMENT_NAMES.
    assert_eq!(page.hidden, 11);
    assert_eq!(page.next_after.as_deref(), Some("doc-206.md"));

    // Blank prefix and absent next_after are omitted when serialized.
    let minimal = documents_page(&json!({"names": ["readme.txt"]}), Some("   ")).unwrap();
    let encoded = serde_json::to_value(&minimal).unwrap();
    assert!(encoded.get("prefix").is_none());
    assert!(encoded.get("next_after").is_none());
    assert_eq!(encoded["names"], json!(["readme.txt"]));
    assert_eq!(encoded["hidden"], 0);
}

#[test]
fn document_text_sanitizes_controls_strips_cr_and_truncates_at_char_cap() {
    assert!(document_text(&json!({"size": 1, "text": "x"})).is_err());
    assert!(document_text(&json!({"name": "a.md", "size": -1, "text": "x"})).is_err());
    assert!(document_text(&json!({"name": "a.md", "size": 1})).is_err());

    let reply = json!({
        "name": "hello\x07world\n.md",
        "size": 42,
        "text": "line1\r\n\tcol\x00mid\x1bend\r"
    });
    let doc: DocumentText = document_text(&reply).unwrap();
    assert_eq!(doc.name, "helloworld.md");
    assert_eq!(doc.size, 42);
    assert_eq!(doc.text, "line1\n\tcol mid end");
    assert!(!doc.cut);

    // Exact cap with embedded CRs does not truncate because CRs are stripped before counting.
    let mut exact = "\r".to_owned();
    exact.push_str(&"a".repeat(MAX_DOCUMENT_CHARS));
    exact.push('\r');
    let exact_doc = document_text(&json!({
        "name": "exact.txt",
        "size": exact.len(),
        "text": exact
    }))
    .unwrap();
    assert_eq!(exact_doc.text.chars().count(), MAX_DOCUMENT_CHARS);
    assert!(!exact_doc.cut);

    // Exceeding MAX_DOCUMENT_CHARS sets cut = true and bounds length.
    let over = "b".repeat(MAX_DOCUMENT_CHARS + 10);
    let cut_doc = document_text(&json!({
        "name": "over.txt",
        "size": over.len(),
        "text": over
    }))
    .unwrap();
    assert_eq!(cut_doc.text.chars().count(), MAX_DOCUMENT_CHARS);
    assert!(cut_doc.cut);
}
