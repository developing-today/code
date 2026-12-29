//! Integration regression tests for `id_android_remote::documents` (Refs #30953).

use anyhow::Result;
use id_android_remote::documents::{
    MAX_DOCUMENT_CHARS, MAX_DOCUMENT_NAMES, MAX_NAME_BYTES, document_frame, document_text,
    documents_frame, documents_page,
};
use serde_json::json;

#[test]
fn documents_and_document_frames_trim_and_reject_invalid_inputs() -> Result<()> {
    let list_all = documents_frame("world.docs.read", Some("   "), None)?;
    assert_eq!(list_all["type"], "documents");
    assert_eq!(list_all["capability"], "world.docs.read");
    assert!(list_all.get("prefix").is_none());
    assert!(list_all.get("after").is_none());

    let list_filtered = documents_frame("world.docs.read", Some(" notes/ "), Some("notes/a.md"))?;
    assert_eq!(list_filtered["prefix"], "notes/");
    assert_eq!(list_filtered["after"], "notes/a.md");

    // Control characters and over-long prefixes/cursors are rejected.
    assert!(documents_frame("world.docs.read", Some("bad\nprefix"), None).is_err());
    let too_long = "x".repeat(MAX_NAME_BYTES + 1);
    assert!(documents_frame("world.docs.read", None, Some(&too_long)).is_err());

    let read = document_frame("world.docs.read", "  README.md  ")?;
    assert_eq!(read["type"], "document");
    assert_eq!(read["name"], "README.md");
    assert!(document_frame("world.docs.read", "   ").is_err());
    assert!(document_frame("world.docs.read", "bad\tname.md").is_err());
    assert!(document_frame("world.docs.read", &too_long).is_err());
    Ok(())
}

#[test]
fn documents_page_filters_unsendable_names_and_caps_page_size() -> Result<()> {
    let over_long = "a".repeat(MAX_NAME_BYTES + 1);
    let mut raw_names = vec![
        json!("   "),
        json!("bad\nname.md"),
        json!(over_long),
    ];
    for idx in 0..(MAX_DOCUMENT_NAMES + 5) {
        raw_names.push(json!(format!("doc-{idx:03}.md")));
    }

    let reply = json!({
        "type": "documents",
        "names": raw_names,
        "next_after": "doc-199.md"
    });
    let page = documents_page(&reply, Some(" doc- "))?;
    assert_eq!(page.prefix.as_deref(), Some("doc-"));
    assert_eq!(page.names.len(), MAX_DOCUMENT_NAMES);
    assert_eq!(page.hidden, 8);
    assert_eq!(page.next_after.as_deref(), Some("doc-199.md"));
    Ok(())
}

#[test]
fn document_text_sanitizes_control_chars_and_truncates_at_limit() -> Result<()> {
    let reply = json!({
        "type": "document",
        "name": "guide\u{0007}.md",
        "size": 128,
        "text": "line1\r\n\tline2\u{0000}end"
    });
    let doc = document_text(&reply)?;
    assert_eq!(doc.name, "guide.md");
    assert_eq!(doc.size, 128);
    assert_eq!(doc.text, "line1\n\tline2 end");
    assert!(!doc.cut);

    let big_text = "z".repeat(MAX_DOCUMENT_CHARS + 10);
    let big_reply = json!({
        "type": "document",
        "name": "large.txt",
        "size": (MAX_DOCUMENT_CHARS + 10) as u64,
        "text": big_text
    });
    let truncated = document_text(&big_reply)?;
    assert_eq!(truncated.text.chars().count(), MAX_DOCUMENT_CHARS);
    assert!(truncated.cut);
    Ok(())
}
