//! Integration tests for [`id_android_remote::documents`] client frame
//! construction, page filtering/capping, and document text sanitization
//! (Refs #30953).

use std::error::Error;

use id_android_remote::documents::{
    MAX_DOCUMENT_CHARS, MAX_DOCUMENT_NAMES, MAX_NAME_BYTES, document_frame, document_text,
    documents_frame, documents_page,
};
use serde_json::json;

#[test]
fn documents_frame_trims_omits_blanks_and_rejects_invalid_inputs() -> Result<(), Box<dyn Error>> {
    let bare = documents_frame("cap-1", Some("   "), Some(""))?;
    assert_eq!(bare, json!({"type": "documents", "capability": "cap-1"}));

    let paged = documents_frame("cap-1", Some(" docs/ "), Some(" docs/a.md "))?;
    assert_eq!(
        paged,
        json!({
            "type": "documents",
            "capability": "cap-1",
            "prefix": "docs/",
            "after": "docs/a.md"
        })
    );

    assert!(documents_frame("cap-1", Some("bad\nprefix"), None).is_err());
    assert!(documents_frame("cap-1", None, Some("bad\tcursor")).is_err());

    let exact_limit = "a".repeat(MAX_NAME_BYTES);
    assert!(documents_frame("cap-1", Some(&exact_limit), None).is_ok());

    let over_limit = "a".repeat(MAX_NAME_BYTES + 1);
    assert!(documents_frame("cap-1", Some(&over_limit), None).is_err());
    assert!(documents_frame("cap-1", None, Some(&over_limit)).is_err());
    Ok(())
}

#[test]
fn document_frame_requires_clean_single_line_name() -> Result<(), Box<dyn Error>> {
    let frame = document_frame("cap-2", "  README.md  ")?;
    assert_eq!(
        frame,
        json!({
            "type": "document",
            "capability": "cap-2",
            "name": "README.md"
        })
    );

    assert!(document_frame("cap-2", "").is_err());
    assert!(document_frame("cap-2", "   ").is_err());
    assert!(document_frame("cap-2", "line1\nline2.md").is_err());
    assert!(document_frame("cap-2", "tab\tname.txt").is_err());
    assert!(document_frame("cap-2", &"z".repeat(MAX_NAME_BYTES + 1)).is_err());
    Ok(())
}

#[test]
fn documents_page_filters_unsendable_names_and_enforces_page_cap() -> Result<(), Box<dyn Error>> {
    let overlong = "k".repeat(MAX_NAME_BYTES + 1);
    let mut raw_names: Vec<String> = (0..(MAX_DOCUMENT_NAMES + 5))
        .map(|i| format!("doc-{i:04}.md"))
        .collect();
    raw_names.insert(0, String::from("   "));
    raw_names.insert(1, String::from("bad\x07bell.md"));
    raw_names.insert(2, overlong);

    let reply = json!({
        "type": "documents",
        "names": raw_names,
        "next_after": "doc-0199.md"
    });
    let page = documents_page(&reply, Some("  doc-  "))?;
    assert_eq!(page.prefix.as_deref(), Some("doc-"));
    assert_eq!(page.names.len(), MAX_DOCUMENT_NAMES);
    assert_eq!(page.names[0], "doc-0000.md");
    assert_eq!(page.hidden, 8);
    assert_eq!(page.next_after.as_deref(), Some("doc-0199.md"));

    // Missing or non-string names array fails cleanly.
    assert!(documents_page(&json!({"type": "documents"}), None).is_err());
    assert!(documents_page(&json!({"type": "documents", "names": [42]}), None).is_err());
    Ok(())
}

#[test]
fn document_text_sanitizes_controls_strips_cr_and_cuts_at_char_cap() -> Result<(), Box<dyn Error>> {
    let reply = json!({
        "type": "document",
        "name": "guide\u{0000}.md",
        "size": 128,
        "text": "line1\r\n\tcol\u{0007}end"
    });
    let doc = document_text(&reply)?;
    assert_eq!(doc.name, "guide.md");
    assert_eq!(doc.size, 128);
    assert_eq!(doc.text, "line1\n\tcol end");
    assert!(!doc.cut);

    let long_body = "x".repeat(MAX_DOCUMENT_CHARS + 25);
    let long_reply = json!({
        "type": "document",
        "name": "large.txt",
        "size": MAX_DOCUMENT_CHARS + 25,
        "text": long_body
    });
    let cut_doc = document_text(&long_reply)?;
    assert_eq!(cut_doc.text.chars().count(), MAX_DOCUMENT_CHARS);
    assert!(cut_doc.cut);

    // Missing required fields return errors.
    assert!(document_text(&json!({"name": "a.md", "text": "hi"})).is_err());
    assert!(document_text(&json!({"size": 2, "text": "hi"})).is_err());
    assert!(document_text(&json!({"name": "a.md", "size": 2})).is_err());
    Ok(())
}
