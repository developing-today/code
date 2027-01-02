//! Contract tests for `id_android_remote::documents` (Refs #30953).

use anyhow::Result;
use id_android_remote::documents::{
    DocumentText, DocumentsPage, MAX_DOCUMENT_CHARS, MAX_DOCUMENT_NAMES, MAX_NAME_BYTES,
    document_frame, document_text, documents_frame, documents_page,
};
use id_android_remote::{
    RemoteInputRefusal, RemoteSessionUpdate, check_client_frame, parse_session_update,
};
use serde_json::json;

#[test]
fn documents_frame_omits_blank_filters_and_enforces_name_bounds() -> Result<()> {
    let bare = documents_frame("cap-1", None, None)?;
    assert_eq!(bare, json!({"type": "documents", "capability": "cap-1"}));
    assert_eq!(check_client_frame(&bare)?, "documents");

    let blank = documents_frame("cap-1", Some("   "), Some("  "))?;
    assert_eq!(blank, json!({"type": "documents", "capability": "cap-1"}));

    let exact_prefix = "p".repeat(MAX_NAME_BYTES);
    let exact_after = "a".repeat(MAX_NAME_BYTES);
    let bounded = documents_frame(
        "cap-1",
        Some(&format!(" {exact_prefix} ")),
        Some(&format!(" {exact_after} ")),
    )?;
    assert_eq!(
        bounded,
        json!({
            "type": "documents",
            "capability": "cap-1",
            "prefix": exact_prefix,
            "after": exact_after,
        })
    );
    assert_eq!(check_client_frame(&bounded)?, "documents");

    let too_long = "x".repeat(MAX_NAME_BYTES + 1);
    assert!(documents_frame("cap-1", Some(&too_long), None).is_err());
    assert!(documents_frame("cap-1", None, Some(&too_long)).is_err());
    for bad in ["a\nb", "a\rb", "a\tb", "a\0b", "a\u{1b}b"] {
        assert!(documents_frame("cap-1", Some(bad), None).is_err());
        assert!(documents_frame("cap-1", None, Some(bad)).is_err());
    }
    Ok(())
}

#[test]
fn document_frame_requires_non_blank_single_line_name() -> Result<()> {
    let exact = "d".repeat(MAX_NAME_BYTES);
    let frame = document_frame("cap-2", &format!("  {exact}  "))?;
    assert_eq!(
        frame,
        json!({"type": "document", "capability": "cap-2", "name": exact})
    );
    assert_eq!(check_client_frame(&frame)?, "document");

    for bad in [
        "",
        "   ",
        "a\nb.md",
        "a\tb.md",
        "a\0b.md",
        &"n".repeat(MAX_NAME_BYTES + 1),
    ] {
        assert!(
            document_frame("cap-2", bad).is_err(),
            "expected document_frame to reject {bad:?}"
        );
    }
    Ok(())
}

#[test]
fn documents_page_filters_unsendable_names_caps_count_and_serializes_cleanly() -> Result<()> {
    let mut raw_names = vec![
        "readme.md".to_owned(),
        "   ".to_owned(),
        "bad\nname.md".to_owned(),
        "x".repeat(MAX_NAME_BYTES + 1),
    ];
    for idx in 0..(MAX_DOCUMENT_NAMES + 4) {
        raw_names.push(format!("doc-{idx:04}.txt"));
    }

    let frame = json!({
        "type": "documents",
        "names": raw_names,
        "next_after": "doc-0198.txt",
    });
    let page = documents_page(&frame, Some("  docs/  "))?;
    assert_eq!(page.prefix.as_deref(), Some("docs/"));
    assert_eq!(page.names.len(), MAX_DOCUMENT_NAMES);
    assert_eq!(page.names[0], "readme.md");
    // 3 unsendable + 5 overflow beyond MAX_DOCUMENT_NAMES (1 readme + 204 generated = 205 sendable)
    assert_eq!(page.hidden, 8);
    assert_eq!(page.next_after.as_deref(), Some("doc-0198.txt"));

    let minimal = documents_page(&json!({"type": "documents", "names": ["a.md"]}), Some("  "))?;
    assert_eq!(
        minimal,
        DocumentsPage {
            prefix: None,
            names: vec!["a.md".to_owned()],
            hidden: 0,
            next_after: None,
        }
    );
    let serialized = serde_json::to_value(&minimal)?;
    assert_eq!(serialized, json!({"names": ["a.md"], "hidden": 0}));

    assert!(documents_page(&json!({"type": "documents"}), None).is_err());
    assert!(documents_page(&json!({"type": "documents", "names": ["ok.md", 42]}), None).is_err());
    Ok(())
}

#[test]
fn document_text_sanitizes_controls_and_applies_char_limit_after_cr_removal() -> Result<()> {
    let frame = json!({
        "type": "document",
        "name": "guide\u{7}\n.md",
        "size": 24,
        "text": "line1\r\nline2\tcol\u{0}\u{1b}\u{7f}end",
    });
    let doc = document_text(&frame)?;
    assert_eq!(
        doc,
        DocumentText {
            name: "guide.md".to_owned(),
            size: 24,
            text: "line1\nline2\tcol   end".to_owned(),
            cut: false,
        }
    );

    // Carriage returns are stripped before counting MAX_DOCUMENT_CHARS.
    let exact_with_cr = format!("\r{}\r", "k".repeat(MAX_DOCUMENT_CHARS));
    let exact_doc = document_text(&json!({
        "type": "document",
        "name": "exact.txt",
        "size": exact_with_cr.len() as u64,
        "text": exact_with_cr,
    }))?;
    assert!(!exact_doc.cut);
    assert_eq!(exact_doc.text.chars().count(), MAX_DOCUMENT_CHARS);

    let over_doc = document_text(&json!({
        "type": "document",
        "name": "over.txt",
        "size": (MAX_DOCUMENT_CHARS + 2) as u64,
        "text": "m".repeat(MAX_DOCUMENT_CHARS + 2),
    }))?;
    assert!(over_doc.cut);
    assert_eq!(over_doc.text.chars().count(), MAX_DOCUMENT_CHARS);

    for malformed in [
        json!({"type": "document", "size": 1, "text": "x"}),
        json!({"type": "document", "name": "a.md", "text": "x"}),
        json!({"type": "document", "name": "a.md", "size": -1, "text": "x"}),
        json!({"type": "document", "name": "a.md", "size": 1}),
    ] {
        assert!(document_text(&malformed).is_err());
    }
    Ok(())
}

#[test]
fn parse_session_update_routes_documents_and_nonfatal_fetch_refusals() -> Result<()> {
    let listing = json!({"type": "documents", "names": ["intro.md"]});
    assert_eq!(
        parse_session_update(&listing)?,
        Some(RemoteSessionUpdate::Documents(listing))
    );

    let read = json!({"type": "document", "name": "intro.md", "size": 2, "text": "hi"});
    assert_eq!(
        parse_session_update(&read)?,
        Some(RemoteSessionUpdate::Document(read))
    );

    let not_found = json!({
        "type": "error",
        "message": "document not found",
        "code": "document_fetch_failed",
    });
    assert_eq!(
        parse_session_update(&not_found)?,
        Some(RemoteSessionUpdate::InputRefused(RemoteInputRefusal {
            event: "document".to_owned(),
            reason: "document not found".to_owned(),
        }))
    );

    let overlong_msg = "e".repeat(121);
    let fallback_list = json!({
        "type": "error",
        "message": overlong_msg,
        "code": "documents_fetch_failed",
    });
    assert_eq!(
        parse_session_update(&fallback_list)?,
        Some(RemoteSessionUpdate::InputRefused(RemoteInputRefusal {
            event: "documents".to_owned(),
            reason: "documents_fetch_failed".to_owned(),
        }))
    );
    Ok(())
}
