#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_import_notion::export::{
    ExportArchive, ExportKind, ExportMatch, MatchConfidence, parse_csv,
};

#[test]
fn parse_csv_handles_quoted_commas_and_escaped_quotes() {
    let rows = parse_csv("Name,Note\n\"Alice, A.\",\"Says \"\"hi\"\"\"\n").unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0], vec!["Name".to_owned(), "Note".to_owned()]);
    assert_eq!(
        rows[1],
        vec!["Alice, A.".to_owned(), "Says \"hi\"".to_owned()]
    );
}

#[test]
fn export_archive_indexes_markdown_and_match_naming_rules() {
    let mut files = BTreeMap::new();
    files.insert(
        "Home 0123456789abcdef0123456789abcdef.md".to_owned(),
        b"# Home

Welcome
"
        .to_vec(),
    );
    let archive = ExportArchive::from_files(files).unwrap();
    assert_eq!(archive.entries().len(), 1);
    assert_eq!(archive.entries()[0].kind, ExportKind::Page);
    assert_eq!(archive.entries()[0].title, "Home");
    assert!(
        archive
            .file("Home 0123456789abcdef0123456789abcdef.md")
            .is_some()
    );

    let exact = ExportMatch {
        kind: ExportKind::Page,
        export_title: "Home".to_owned(),
        confidence: MatchConfidence::UuidExact,
        inventory_id: Some("id-1".to_owned()),
        candidates: Vec::new(),
        api_title: None,
    };
    assert!(!exact.needs_naming());

    let unmatched = ExportMatch {
        kind: ExportKind::Page,
        export_title: "Orphan".to_owned(),
        confidence: MatchConfidence::Unmatched,
        inventory_id: None,
        candidates: Vec::new(),
        api_title: None,
    };
    assert!(unmatched.needs_naming());
}
