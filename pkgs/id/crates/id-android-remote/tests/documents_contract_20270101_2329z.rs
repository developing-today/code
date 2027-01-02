//! Contract tests for `id_android_remote::documents` (#30953).

use id_android_remote::documents::{
    DocumentText, DocumentsPage, MAX_DOCUMENT_CHARS, MAX_DOCUMENT_NAMES, MAX_NAME_BYTES,
    document_frame, document_text, documents_frame, documents_page,
};
use serde_json::json;

#[test]
fn documents_frame_handles_optional_prefix_and_cursor_boundaries() -> anyhow::Result<()> {
    let plain = documents_frame("cap", None, None)?;
    assert_eq!(plain, json!({ "type": "documents", "capability": "cap" }));

    let blank = documents_frame("cap", Some("   "), Some("\t"))?;
    assert_eq!(blank, json!({ "type": "documents", "capability": "cap" }));

    let exact = "p".repeat(MAX_NAME_BYTES);
    let scoped = documents_frame("cap", Some(&exact), Some(" page-2.md "))?;
    assert_eq!(
        scoped,
        json!({
            "type": "documents",
            "capability": "cap",
            "prefix": exact,
            "after": "page-2.md",
        })
    );
    Ok(())
}

#[test]
fn documents_frame_rejects_control_chars_and_oversize_inputs() {
    assert!(documents_frame("cap", Some("a\nb"), None).is_err());
    assert!(documents_frame("cap", None, Some("c\rd")).is_err());
    assert!(documents_frame("cap", Some("e\u{0007}f"), None).is_err());
    assert!(documents_frame("cap", Some(&"a".repeat(MAX_NAME_BYTES + 1)), None).is_err());
    assert!(documents_frame("cap", None, Some(&"b".repeat(MAX_NAME_BYTES + 1))).is_err());
}

#[test]
fn document_frame_requires_a_valid_single_line_name() -> anyhow::Result<()> {
    let ok = document_frame("cap", "  guide.md  ")?;
    assert_eq!(
        ok,
        json!({ "type": "document", "capability": "cap", "name": "guide.md" })
    );

    let max_name = "n".repeat(MAX_NAME_BYTES);
    let boundary = document_frame("cap", &max_name)?;
    assert_eq!(boundary["name"].as_str(), Some(max_name.as_str()));

    assert!(document_frame("cap", "").is_err());
    assert!(document_frame("cap", "   ").is_err());
    assert!(document_frame("cap", "dir\tfile.md").is_err());
    assert!(document_frame("cap", "dir\nfile.md").is_err());
    assert!(document_frame("cap", &"x".repeat(MAX_NAME_BYTES + 1)).is_err());
    Ok(())
}

#[test]
fn documents_page_filters_unsendable_names_and_preserves_cursor() -> anyhow::Result<()> {
    let too_long = "z".repeat(MAX_NAME_BYTES + 1);
    let frame = json!({
        "type": "documents",
        "names": ["alpha.md", "   ", "bad\nname.md", too_long, "beta.txt"],
        "next_after": "beta.txt",
    });
    let page = documents_page(&frame, Some("  a  "))?;
    assert_eq!(
        page,
        DocumentsPage {
            prefix: Some("a".to_owned()),
            names: vec!["alpha.md".to_owned(), "beta.txt".to_owned()],
            hidden: 3,
            next_after: Some("beta.txt".to_owned()),
        }
    );

    assert!(documents_page(&json!({ "type": "documents" }), None).is_err());
    assert!(documents_page(&json!({ "type": "documents", "names": [42] }), None).is_err());
    Ok(())
}

#[test]
fn documents_page_enforces_max_document_names_cap() -> anyhow::Result<()> {
    let names: Vec<String> = (0..MAX_DOCUMENT_NAMES + 5)
        .map(|i| format!("doc-{i:04}.md"))
        .collect();
    let page = documents_page(
        &json!({ "type": "documents", "names": names }),
        Some("   "),
    )?;
    assert_eq!(page.names.len(), MAX_DOCUMENT_NAMES);
    assert_eq!(page.hidden, 5);
    assert_eq!(page.prefix, None);
    assert_eq!(page.next_after, None);
    Ok(())
}

#[test]
fn document_text_sanitizes_controls_and_truncates_at_limit() -> anyhow::Result<()> {
    let frame = json!({
        "type": "document",
        "name": "re\u{0007}adme.md",
        "size": 18,
        "text": "line1\r\nline2\t\u{001b}ok",
    });
    let doc = document_text(&frame)?;
    assert_eq!(
        doc,
        DocumentText {
            name: "readme.md".to_owned(),
            size: 18,
            text: "line1\nline2\t ok".to_owned(),
            cut: false,
        }
    );

    let exact_raw = "k".repeat(MAX_DOCUMENT_CHARS);
    let exact = document_text(&json!({
        "type": "document",
        "name": "exact.txt",
        "size": MAX_DOCUMENT_CHARS as u64,
        "text": exact_raw,
    }))?;
    assert!(!exact.cut);
    assert_eq!(exact.text.chars().count(), MAX_DOCUMENT_CHARS);

    let long = document_text(&json!({
        "type": "document",
        "name": "long.txt",
        "size": (MAX_DOCUMENT_CHARS + 3) as u64,
        "text": "m".repeat(MAX_DOCUMENT_CHARS + 3),
    }))?;
    assert!(long.cut);
    assert_eq!(long.text.chars().count(), MAX_DOCUMENT_CHARS);

    assert!(document_text(&json!({ "type": "document", "name": "a.md", "size": 1 })).is_err());
    assert!(document_text(&json!({ "type": "document", "name": "a.md", "text": "x" })).is_err());
    assert!(document_text(&json!({ "type": "document", "size": 1, "text": "x" })).is_err());
    Ok(())
}
