//! Android shell integration tests for `id_android_remote::records` and
//! `id_android_remote::documents` covering contract frame generation,
//! control-character and byte-bound validation, deterministic sorting,
//! pagination cursors, and bounded document truncation.
//!
//! Refs #30665, Refs #30953.

use anyhow::Result;
use id_android_remote::documents::{
    MAX_DOCUMENT_CHARS, MAX_DOCUMENT_NAMES, MAX_NAME_BYTES, document_frame, document_text,
    documents_frame, documents_page,
};
use id_android_remote::records::{MAX_PREFIX_BYTES, MAX_RECORD_ROWS, records_frame, records_page};
use serde_json::{Map, Value, json};

#[test]
fn records_frame_trims_valid_bounds_and_rejects_bad_prefixes() -> Result<()> {
    let bare = records_frame("cap-ro", Some("   "), Some("\t"))?;
    assert_eq!(bare, json!({"type": "records", "capability": "cap-ro"}));

    let scoped = records_frame("cap-ro", Some(" app/ "), Some("app/k1"))?;
    assert_eq!(scoped["type"], "records");
    assert_eq!(scoped["prefix"], "app/");
    assert_eq!(scoped["after"], "app/k1");

    assert!(records_frame("cap-ro", Some("bad\nline"), None).is_err());
    assert!(records_frame("cap-ro", Some(&"a".repeat(MAX_PREFIX_BYTES + 1)), None).is_err());
    assert!(records_frame("cap-ro", None, Some(&"b".repeat(MAX_PREFIX_BYTES + 1))).is_err());
    Ok(())
}

#[test]
fn records_page_sorts_sanitizes_and_bounds_rows() -> Result<()> {
    let reply = json!({
        "type": "records",
        "sequence": 42,
        "next_after": "z/9",
        "records": {
            "z/2": true,
            "a/1": "ok\u{1b}[31m",
            "m/0": {"nested": 1}
        }
    });
    let page = records_page(&reply, Some("a/"))?;
    assert_eq!(page.sequence, 42);
    assert_eq!(page.prefix.as_deref(), Some("a/"));
    assert_eq!(page.next_after.as_deref(), Some("z/9"));
    assert_eq!(page.hidden, 0);
    let keys: Vec<&str> = page.rows.iter().map(|r| r.key.as_str()).collect();
    assert_eq!(keys, vec!["a/1", "m/0", "z/2"]);
    assert_eq!(page.rows[0].value, "ok [31m");

    let mut overflow = Map::new();
    for i in 0..(MAX_RECORD_ROWS + 4) {
        overflow.insert(format!("k{i:04}"), json!("v".repeat(400)));
    }
    let big = json!({
        "type": "records",
        "sequence": 43,
        "records": Value::Object(overflow),
    });
    let bounded = records_page(&big, None)?;
    assert_eq!(bounded.rows.len(), MAX_RECORD_ROWS);
    assert_eq!(bounded.hidden, 4);
    assert!(bounded.rows[0].value.ends_with('…'));
    Ok(())
}

#[test]
fn documents_frame_and_page_enforce_limits_and_filter_controls() -> Result<()> {
    let list_all = documents_frame("cap-doc", Some(" "), None)?;
    assert_eq!(
        list_all,
        json!({"type": "documents", "capability": "cap-doc"})
    );

    let list_scoped = documents_frame("cap-doc", Some(" docs/ "), Some("docs/a.md"))?;
    assert_eq!(list_scoped["prefix"], "docs/");
    assert_eq!(list_scoped["after"], "docs/a.md");
    assert!(documents_frame("cap-doc", Some("bad\rname"), None).is_err());
    assert!(documents_frame("cap-doc", Some(&"d".repeat(MAX_NAME_BYTES + 1)), None).is_err());

    let read_one = document_frame("cap-doc", " readme.md ")?;
    assert_eq!(
        read_one,
        json!({"type": "document", "capability": "cap-doc", "name": "readme.md"})
    );
    assert!(document_frame("cap-doc", "   ").is_err());
    assert!(document_frame("cap-doc", "tab\tname.md").is_err());

    let page_frame = json!({
        "type": "documents",
        "names": ["alpha.md", "bad\nfile.md", "beta.md"],
        "next_after": "beta.md",
    });
    let page = documents_page(&page_frame, Some("  "))?;
    assert_eq!(
        page.names,
        vec!["alpha.md".to_owned(), "beta.md".to_owned()]
    );
    assert_eq!(page.hidden, 1);
    assert_eq!(page.prefix, None);
    assert_eq!(page.next_after.as_deref(), Some("beta.md"));

    let many: Vec<String> = (0..(MAX_DOCUMENT_NAMES + 2))
        .map(|i| format!("doc-{i:04}.md"))
        .collect();
    let capped = documents_page(&json!({"type": "documents", "names": many}), None)?;
    assert_eq!(capped.names.len(), MAX_DOCUMENT_NAMES);
    assert_eq!(capped.hidden, 2);
    Ok(())
}

#[test]
fn document_text_normalizes_newlines_and_marks_overlong_text_cut() -> Result<()> {
    let small = json!({
        "type": "document",
        "name": "notes.md",
        "size": 14,
        "text": "line1\r\nline2\u{7}\tend"
    });
    let parsed = document_text(&small)?;
    assert_eq!(parsed.name, "notes.md");
    assert_eq!(parsed.size, 14);
    assert_eq!(parsed.text, "line1\nline2 \tend");
    assert!(!parsed.cut);

    let huge = json!({
        "type": "document",
        "name": "large.txt",
        "size": (MAX_DOCUMENT_CHARS + 50) as u64,
        "text": "x".repeat(MAX_DOCUMENT_CHARS + 50),
    });
    let cut_doc = document_text(&huge)?;
    assert!(cut_doc.cut);
    assert!(cut_doc.text.chars().count() <= MAX_DOCUMENT_CHARS);
    Ok(())
}
