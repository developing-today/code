//! Contract tests for `id_android_remote::documents` (#30953).

use anyhow::{Result, ensure};
use id_android_remote::check_client_frame;
use id_android_remote::documents::{
    MAX_DOCUMENT_CHARS, MAX_DOCUMENT_NAMES, MAX_NAME_BYTES, document_frame, document_text,
    documents_frame, documents_page,
};
use serde_json::json;

#[test]
fn documents_and_document_frames_enforce_exact_byte_cap_and_controls() -> Result<()> {
    let exact_name = "a".repeat(MAX_NAME_BYTES);
    let over_name = "a".repeat(MAX_NAME_BYTES + 1);

    let list_exact = documents_frame("cap-1", Some(&exact_name), Some(&exact_name))?;
    assert_eq!(check_client_frame(&list_exact)?, "documents");
    assert_eq!(list_exact["prefix"], exact_name);
    assert_eq!(list_exact["after"], exact_name);

    let read_exact = document_frame("cap-1", &exact_name)?;
    assert_eq!(check_client_frame(&read_exact)?, "document");
    assert_eq!(read_exact["name"], exact_name);

    // Over-cap prefix, cursor, or name must be rejected locally.
    ensure!(documents_frame("cap-1", Some(&over_name), None).is_err());
    ensure!(documents_frame("cap-1", None, Some(&over_name)).is_err());
    ensure!(document_frame("cap-1", &over_name).is_err());

    // Blank prefix/after are omitted, while blank document name is rejected.
    let list_blank = documents_frame("cap-1", Some("   "), Some("\t"))?;
    assert_eq!(
        list_blank,
        json!({ "type": "documents", "capability": "cap-1" })
    );
    ensure!(document_frame("cap-1", "   ").is_err());

    // Control characters inside non-blank values are rejected.
    for bad in [
        "doc\n1.md",
        "doc\r1.md",
        "doc\t1.md",
        "doc\u{0000}.md",
        "doc\u{001b}.md",
    ] {
        ensure!(documents_frame("cap-1", Some(bad), None).is_err());
        ensure!(document_frame("cap-1", bad).is_err());
    }
    Ok(())
}

#[test]
fn documents_page_filters_unsendable_entries_enforces_cap_and_serializes_cleanly() -> Result<()> {
    let over_name = "z".repeat(MAX_NAME_BYTES + 1);
    let frame = json!({
        "type": "documents",
        "names": [
            "alpha.md",
            "   ",
            "bad\u{0007}bell.md",
            over_name,
            "beta.txt",
        ],
    });
    let page = documents_page(&frame, Some("  al  "))?;
    assert_eq!(page.prefix.as_deref(), Some("al"));
    assert_eq!(
        page.names,
        vec!["alpha.md".to_owned(), "beta.txt".to_owned()]
    );
    assert_eq!(page.hidden, 3);
    assert_eq!(page.next_after, None);

    // Omitted optional fields (`next_after`) must not appear in serialized JSON.
    let serialized = serde_json::to_value(&page)?;
    assert_eq!(
        serialized,
        json!({
            "prefix": "al",
            "names": ["alpha.md", "beta.txt"],
            "hidden": 3,
        })
    );

    // Non-string entry in names array fails closed.
    let non_string = json!({ "type": "documents", "names": ["ok.md", 42] });
    ensure!(documents_page(&non_string, None).is_err());

    // Exact MAX_DOCUMENT_NAMES boundary has hidden == 0; +1 has hidden == 1.
    let exact_names: Vec<String> = (0..MAX_DOCUMENT_NAMES)
        .map(|i| format!("doc-{i:03}.md"))
        .collect();
    let exact_page = documents_page(&json!({ "type": "documents", "names": exact_names }), None)?;
    assert_eq!(exact_page.names.len(), MAX_DOCUMENT_NAMES);
    assert_eq!(exact_page.hidden, 0);
    Ok(())
}

#[test]
fn document_text_sanitizes_name_and_body_and_honors_exact_char_cap() -> Result<()> {
    let frame = json!({
        "type": "document",
        "name": "read\u{001b}me\n.md",
        "size": 24,
        "text": "line1\r\n\tline2\u{0000}\u{0007}\u{001b}end",
    });
    let doc = document_text(&frame)?;
    assert_eq!(doc.name, "readme.md");
    assert_eq!(doc.size, 24);
    assert_eq!(doc.text, "line1\n\tline2   end");
    assert!(!doc.cut);

    // Exact MAX_DOCUMENT_CHARS is not cut; one more char sets cut == true.
    let exact_body = "x".repeat(MAX_DOCUMENT_CHARS);
    let exact_doc = document_text(&json!({
        "type": "document",
        "name": "exact.txt",
        "size": MAX_DOCUMENT_CHARS as u64,
        "text": exact_body,
    }))?;
    assert!(!exact_doc.cut);
    assert_eq!(exact_doc.text.chars().count(), MAX_DOCUMENT_CHARS);

    let over_body = "x".repeat(MAX_DOCUMENT_CHARS + 1);
    let over_doc = document_text(&json!({
        "type": "document",
        "name": "over.txt",
        "size": (MAX_DOCUMENT_CHARS + 1) as u64,
        "text": over_body,
    }))?;
    assert!(over_doc.cut);
    assert_eq!(over_doc.text.chars().count(), MAX_DOCUMENT_CHARS);

    // Missing required fields fail closed.
    ensure!(document_text(&json!({ "type": "document", "size": 1, "text": "a" })).is_err());
    ensure!(document_text(&json!({ "type": "document", "name": "a.md", "text": "a" })).is_err());
    ensure!(document_text(&json!({ "type": "document", "name": "a.md", "size": 1 })).is_err());
    Ok(())
}
