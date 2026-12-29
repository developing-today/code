#![allow(missing_docs)]

use anyhow::Result;
use id_android_remote::documents::{
    MAX_DOCUMENT_CHARS, MAX_DOCUMENT_NAMES, MAX_NAME_BYTES, document_frame, document_text,
    documents_frame, documents_page,
};
use serde_json::json;

#[test]
fn documents_and_document_frames_trim_and_validate_inputs() -> Result<()> {
    let list_all = documents_frame("world.docs", Some("   "), None)?;
    assert_eq!(
        list_all,
        json!({"type": "documents", "capability": "world.docs"})
    );

    let list_scoped = documents_frame("world.docs", Some(" notes/ "), Some(" notes/a.md "))?;
    assert_eq!(
        list_scoped,
        json!({
            "type": "documents",
            "capability": "world.docs",
            "prefix": "notes/",
            "after": "notes/a.md",
        })
    );

    let read_one = document_frame("world.docs", " readme.md ")?;
    assert_eq!(
        read_one,
        json!({
            "type": "document",
            "capability": "world.docs",
            "name": "readme.md",
        })
    );

    assert!(document_frame("world.docs", "").is_err());
    assert!(document_frame("world.docs", "   ").is_err());
    assert!(document_frame("world.docs", "bad\nname.md").is_err());
    assert!(document_frame("world.docs", &"n".repeat(MAX_NAME_BYTES + 1)).is_err());
    assert!(documents_frame("world.docs", Some("a\rb"), None).is_err());
    assert!(documents_frame("world.docs", None, Some(&"c".repeat(MAX_NAME_BYTES + 1))).is_err());
    Ok(())
}

#[test]
fn documents_page_filters_unsendable_names_and_caps_page_size() -> Result<()> {
    let oversize = "z".repeat(MAX_NAME_BYTES + 1);
    let reply = json!({
        "type": "documents",
        "names": ["intro.md", "   ", "bad\nline.md", oversize, "guide.txt"],
        "next_after": "guide.txt",
    });
    let page = documents_page(&reply, Some(" docs/ "))?;
    assert_eq!(page.prefix.as_deref(), Some("docs/"));
    assert_eq!(
        page.names,
        vec!["intro.md".to_owned(), "guide.txt".to_owned()]
    );
    assert_eq!(page.hidden, 3);
    assert_eq!(page.next_after.as_deref(), Some("guide.txt"));

    let many: Vec<String> = (0..MAX_DOCUMENT_NAMES + 4)
        .map(|i| format!("doc-{i:04}.md"))
        .collect();
    let capped = documents_page(&json!({"type": "documents", "names": many}), None)?;
    assert_eq!(capped.names.len(), MAX_DOCUMENT_NAMES);
    assert_eq!(capped.hidden, 4);

    // Non-array or non-string entries fail cleanly.
    assert!(documents_page(&json!({"type": "documents"}), None).is_err());
    assert!(documents_page(&json!({"type": "documents", "names": [123]}), None).is_err());
    Ok(())
}

#[test]
fn document_text_preserves_newlines_tabs_strips_cr_and_caps_chars() -> Result<()> {
    let reply = json!({
        "type": "document",
        "name": "notes\u{0007}.md",
        "size": 24,
        "text": "line1\r\nline2\tcol\u{001b}!",
    });
    let doc = document_text(&reply)?;
    assert_eq!(doc.name, "notes.md");
    assert_eq!(doc.size, 24);
    assert_eq!(doc.text, "line1\nline2\tcol !");
    assert!(!doc.cut);

    let big = json!({
        "type": "document",
        "name": "big.txt",
        "size": 70_000,
        "text": "a".repeat(MAX_DOCUMENT_CHARS + 10),
    });
    let cut_doc = document_text(&big)?;
    assert!(cut_doc.cut);
    assert_eq!(cut_doc.text.chars().count(), MAX_DOCUMENT_CHARS);

    // Missing required fields fail cleanly.
    assert!(document_text(&json!({"name": "a.md", "text": "hi"})).is_err());
    assert!(document_text(&json!({"size": 2, "text": "hi"})).is_err());
    assert!(document_text(&json!({"name": "a.md", "size": 2})).is_err());
    Ok(())
}
