//! Integration tests for `id_android_remote::documents` (Refs #30953).

use id_android_remote::check_client_frame;
use id_android_remote::documents::{
    DocumentText, DocumentsPage, MAX_DOCUMENT_CHARS, MAX_DOCUMENT_NAMES, MAX_NAME_BYTES,
    document_frame, document_text, documents_frame, documents_page,
};
use serde_json::json;

#[test]
fn documents_frame_trims_omits_blank_and_enforces_name_limits() {
    let blank_opts = documents_frame("cap-1", Some("   "), Some(""));
    assert!(blank_opts.is_ok());
    if let Ok(frame) = blank_opts {
        assert_eq!(frame["type"], "documents");
        assert_eq!(frame["capability"], "cap-1");
        assert!(frame.get("prefix").is_none());
        assert!(frame.get("after").is_none());
        assert_eq!(
            check_client_frame(&frame).ok().as_deref(),
            Some("documents")
        );
    }

    let trimmed = documents_frame("cap-1", Some("  notes/  "), Some("  notes/a.md  "));
    assert!(trimmed.is_ok());
    if let Ok(frame) = trimmed {
        assert_eq!(frame["prefix"], "notes/");
        assert_eq!(frame["after"], "notes/a.md");
        assert_eq!(
            check_client_frame(&frame).ok().as_deref(),
            Some("documents")
        );
    }

    let exact_max = "a".repeat(MAX_NAME_BYTES);
    assert!(documents_frame("cap-1", Some(&exact_max), None).is_ok());

    let over_max = "a".repeat(MAX_NAME_BYTES + 1);
    assert!(documents_frame("cap-1", Some(&over_max), None).is_err());
    assert!(documents_frame("cap-1", Some("bad\nline"), None).is_err());
    assert!(documents_frame("cap-1", None, Some("bad\tcursor")).is_err());
}

#[test]
fn document_frame_requires_non_blank_single_line_name() {
    let ok_frame = document_frame("cap-1", "  readme.md  ");
    assert!(ok_frame.is_ok());
    if let Ok(frame) = ok_frame {
        assert_eq!(frame["type"], "document");
        assert_eq!(frame["name"], "readme.md");
        assert_eq!(check_client_frame(&frame).ok().as_deref(), Some("document"));
    }

    assert!(document_frame("cap-1", "").is_err());
    assert!(document_frame("cap-1", "   ").is_err());
    assert!(document_frame("cap-1", "bad\x07name.md").is_err());
    let over_max = "x".repeat(MAX_NAME_BYTES + 1);
    assert!(document_frame("cap-1", &over_max).is_err());
}

#[test]
fn documents_page_filters_unsendable_names_and_caps_at_max_document_names() {
    let mut raw_names: Vec<String> = (0..MAX_DOCUMENT_NAMES + 5)
        .map(|i| format!("doc-{i:03}.md"))
        .collect();
    raw_names.push("   ".to_owned());
    raw_names.push("ctrl\nname.md".to_owned());
    raw_names.push("z".repeat(MAX_NAME_BYTES + 1));

    let reply = json!({
        "type": "documents",
        "names": raw_names,
        "next_after": "doc-204.md",
    });

    let page = documents_page(&reply, Some("  doc-  "));
    assert!(page.is_ok());
    if let Ok(page) = page {
        assert_eq!(page.prefix.as_deref(), Some("doc-"));
        assert_eq!(page.names.len(), MAX_DOCUMENT_NAMES);
        assert_eq!(page.hidden, 8);
        assert_eq!(page.next_after.as_deref(), Some("doc-204.md"));
    }

    assert_eq!(
        documents_page(
            &json!({"type": "documents", "names": ["a.md"]}),
            Some("   ")
        )
        .ok(),
        Some(DocumentsPage {
            prefix: None,
            names: vec!["a.md".to_owned()],
            hidden: 0,
            next_after: None,
        })
    );

    assert!(documents_page(&json!({"type": "documents"}), None).is_err());
    assert!(documents_page(&json!({"type": "documents", "names": [42]}), None).is_err());
}

#[test]
fn document_text_sanitizes_controls_and_marks_truncation_at_char_limit() {
    let reply = json!({
        "type": "document",
        "name": "guide\x07.md",
        "size": 19,
        "text": "line1\r\n\tcol\x07end",
    });
    assert_eq!(
        document_text(&reply).ok(),
        Some(DocumentText {
            name: "guide.md".to_owned(),
            size: 19,
            text: "line1\n\tcol end".to_owned(),
            cut: false,
        })
    );

    let exact_text = "a".repeat(MAX_DOCUMENT_CHARS);
    let exact_reply = json!({
        "type": "document",
        "name": "exact.txt",
        "size": MAX_DOCUMENT_CHARS,
        "text": exact_text,
    });
    let exact_parsed = document_text(&exact_reply);
    assert!(exact_parsed.is_ok());
    if let Ok(doc) = exact_parsed {
        assert!(!doc.cut);
        assert_eq!(doc.text.chars().count(), MAX_DOCUMENT_CHARS);
    }

    let over_text = "b".repeat(MAX_DOCUMENT_CHARS + 1);
    let over_reply = json!({
        "type": "document",
        "name": "over.txt",
        "size": MAX_DOCUMENT_CHARS + 1,
        "text": over_text,
    });
    let over_parsed = document_text(&over_reply);
    assert!(over_parsed.is_ok());
    if let Ok(doc) = over_parsed {
        assert!(doc.cut);
        assert_eq!(doc.text.chars().count(), MAX_DOCUMENT_CHARS);
    }

    assert!(document_text(&json!({"type": "document", "size": 1, "text": "x"})).is_err());
    assert!(document_text(&json!({"type": "document", "name": "a.md", "text": "x"})).is_err());
    assert!(document_text(&json!({"type": "document", "name": "a.md", "size": 1})).is_err());
}
