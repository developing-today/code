#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_web::{
    markdown_to_prosemirror, plain_text_to_prosemirror, prosemirror_to_markdown,
    raw_text_to_prosemirror,
};

#[test]
fn markdown_to_prosemirror_and_back_preserves_headings_and_text() {
    let doc = markdown_to_prosemirror("# Hello\n\nThis is a paragraph.\n");
    assert_eq!(doc["type"], "doc");
    let rendered = prosemirror_to_markdown(&doc).unwrap();
    assert!(rendered.contains("Hello"));
    assert!(rendered.contains("This is a paragraph."));
}

#[test]
fn plain_text_to_prosemirror_splits_lines_into_doc_nodes() {
    let doc = plain_text_to_prosemirror("first line\nsecond line");
    assert_eq!(doc["type"], "doc");
    let content = doc["content"].as_array().unwrap();
    assert!(!content.is_empty());
}

#[test]
fn raw_text_to_prosemirror_wraps_verbatim_text() {
    let doc = raw_text_to_prosemirror("fn main() {}\n");
    assert_eq!(doc["type"], "doc");
    assert!(doc.to_string().contains("fn main() {}"));
}
