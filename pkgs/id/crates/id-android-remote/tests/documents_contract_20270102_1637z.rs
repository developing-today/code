//! Contract tests for `id_android_remote::documents` (#30953, #1831).
//!
//! Verifies `documents_frame` and `document_frame` trimming, byte-length
//! and control-character boundaries, `documents_page` filtering and
//! pagination limits, `document_text` sanitization and truncation, and
//! `parse_session_update` integration for document frames and refusals.

use anyhow::Result;
use id_android_remote::{
    RemoteInputRefusal, RemoteSessionUpdate, check_client_frame,
    documents::{
        DocumentText, DocumentsPage, MAX_DOCUMENT_CHARS, MAX_DOCUMENT_NAMES, MAX_NAME_BYTES,
        document_frame, document_text, documents_frame, documents_page,
    },
    parse_session_update,
};
use serde_json::json;

#[test]
fn documents_and_document_frames_enforce_trimming_and_exact_name_bounds() -> Result<()> {
    assert_eq!(MAX_DOCUMENT_NAMES, 200);
    assert_eq!(MAX_NAME_BYTES, 256);
    assert_eq!(MAX_DOCUMENT_CHARS, 64 * 1024);

    let bare = documents_frame("cap-1", None, Some("   "))?;
    assert_eq!(bare, json!({"type": "documents", "capability": "cap-1"}));
    assert_eq!(check_client_frame(&bare)?, "documents");

    let exact_name = "a".repeat(MAX_NAME_BYTES);
    let listed = documents_frame("cap-1", Some(&format!("  {exact_name}  ")), Some("b.md"))?;
    assert_eq!(
        listed,
        json!({
            "type": "documents",
            "capability": "cap-1",
            "prefix": exact_name,
            "after": "b.md",
        })
    );
    assert_eq!(check_client_frame(&listed)?, "documents");

    let read = document_frame("cap-1", &format!("  {exact_name}  "))?;
    assert_eq!(
        read,
        json!({
            "type": "document",
            "capability": "cap-1",
            "name": exact_name,
        })
    );
    assert_eq!(check_client_frame(&read)?, "document");

    let overlong = "a".repeat(MAX_NAME_BYTES + 1);
    assert!(documents_frame("cap-1", Some(&overlong), None).is_err());
    assert!(documents_frame("cap-1", None, Some(&overlong)).is_err());
    assert!(document_frame("cap-1", &overlong).is_err());

    for bad in ["a\nb", "a\rb", "a\tb", "a\0b", "a\u{7f}b"] {
        assert!(documents_frame("cap-1", Some(bad), None).is_err());
        assert!(documents_frame("cap-1", None, Some(bad)).is_err());
        assert!(document_frame("cap-1", bad).is_err());
    }
    assert!(document_frame("cap-1", "").is_err());
    assert!(document_frame("cap-1", "   ").is_err());
    Ok(())
}

#[test]
fn documents_page_filters_unsendable_names_caps_limit_and_serializes_cleanly() -> Result<()> {
    let overlong = "z".repeat(MAX_NAME_BYTES + 1);
    let exact = "y".repeat(MAX_NAME_BYTES);
    let frame = json!({
        "type": "documents",
        "names": ["", "   ", "bad\n.md", overlong, exact, "guide.md"],
        "next_after": "guide.md",
    });
    let page = documents_page(&frame, Some("  docs/  "))?;
    assert_eq!(
        page,
        DocumentsPage {
            prefix: Some("docs/".to_owned()),
            names: vec![exact, "guide.md".to_owned()],
            hidden: 4,
            next_after: Some("guide.md".to_owned()),
        }
    );

    let minimal = documents_page(&json!({"type": "documents", "names": ["a.md"]}), Some("  "))?;
    assert_eq!(minimal.prefix, None);
    assert_eq!(minimal.next_after, None);
    assert_eq!(
        serde_json::to_value(&minimal)?,
        json!({"names": ["a.md"], "hidden": 0})
    );

    let overflow_names: Vec<String> = (0..MAX_DOCUMENT_NAMES + 5)
        .map(|i| format!("doc-{i:04}.md"))
        .collect();
    let capped = documents_page(
        &json!({"type": "documents", "names": overflow_names}),
        None,
    )?;
    assert_eq!(capped.names.len(), MAX_DOCUMENT_NAMES);
    assert_eq!(capped.hidden, 5);

    assert!(documents_page(&json!({"type": "documents"}), None).is_err());
    assert!(documents_page(&json!({"type": "documents", "names": ["ok.md", 42]}), None).is_err());
    Ok(())
}

#[test]
fn document_text_sanitizes_controls_and_cuts_at_exact_char_limit() -> Result<()> {
    let frame = json!({
        "type": "document",
        "name": "no\u{7}tes\n.md",
        "size": 24,
        "text": "line1\r\n\tbell\u{7}esc\u{1b}nul\0end",
    });
    let doc = document_text(&frame)?;
    assert_eq!(
        doc,
        DocumentText {
            name: "notes.md".to_owned(),
            size: 24,
            text: "line1\n\tbell esc nul end".to_owned(),
            cut: false,
        }
    );

    let exact_with_cr = format!("{}\r\r\r", "x".repeat(MAX_DOCUMENT_CHARS));
    let exact_doc = document_text(&json!({
        "type": "document",
        "name": "exact.txt",
        "size": exact_with_cr.len(),
        "text": exact_with_cr,
    }))?;
    assert!(!exact_doc.cut);
    assert_eq!(exact_doc.text.chars().count(), MAX_DOCUMENT_CHARS);

    let over_text = "x".repeat(MAX_DOCUMENT_CHARS + 1);
    let cut_doc = document_text(&json!({
        "type": "document",
        "name": "over.txt",
        "size": over_text.len(),
        "text": over_text,
    }))?;
    assert!(cut_doc.cut);
    assert_eq!(cut_doc.text.chars().count(), MAX_DOCUMENT_CHARS);

    for bad in [
        json!({"type": "document", "size": 1, "text": "a"}),
        json!({"type": "document", "name": "a.md", "text": "a"}),
        json!({"type": "document", "name": "a.md", "size": -1, "text": "a"}),
        json!({"type": "document", "name": "a.md", "size": 1}),
    ] {
        assert!(document_text(&bad).is_err());
    }
    Ok(())
}

#[test]
fn parse_session_update_maps_document_replies_and_nonfatal_refusals() -> Result<()> {
    let listing = json!({"type": "documents", "names": ["readme.md"]});
    assert_eq!(
        parse_session_update(&listing)?,
        Some(RemoteSessionUpdate::Documents(listing))
    );

    let read = json!({"type": "document", "name": "readme.md", "size": 2, "text": "hi"});
    assert_eq!(
        parse_session_update(&read)?,
        Some(RemoteSessionUpdate::Document(read))
    );

    let doc_missing = json!({
        "type": "error",
        "code": "document_fetch_failed",
        "message": "document not found",
    });
    assert_eq!(
        parse_session_update(&doc_missing)?,
        Some(RemoteSessionUpdate::InputRefused(RemoteInputRefusal {
            event: "document".to_owned(),
            reason: "document not found".to_owned(),
        }))
    );

    let long_msg = "m".repeat(121);
    let list_long = json!({
        "type": "error",
        "code": "documents_fetch_failed",
        "message": long_msg,
    });
    assert_eq!(
        parse_session_update(&list_long)?,
        Some(RemoteSessionUpdate::InputRefused(RemoteInputRefusal {
            event: "documents".to_owned(),
            reason: "documents_fetch_failed".to_owned(),
        }))
    );
    Ok(())
}
