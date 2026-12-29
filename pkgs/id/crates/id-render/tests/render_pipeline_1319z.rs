//! Contract tests for `id-render` semantic markup parsing, vocabulary
//! validation, assertion checking, and source-located build diagnostics.

use id_render::{parse, parse_and_validate, validate};

const VALID_ACCOUNT_DOC: &str = r#"<document version="1">
  <page title="Account settings">
    <heading level="1">Account settings</heading>
    <form action="save-account">
      <field kind="text" label="Display name" bind="account.name" required></field>
      <field kind="choice" label="Language" bind="account.language"
             options="state.languages"></field>
      <alert kind="error" show="account.errors.name">Name is required.</alert>
      <button action="save-account" confirm="Save account changes?">Save</button>
    </form>
  </page>
</document>"#;

#[test]
fn valid_semantic_document_parses_and_validates_cleanly() {
    let parsed = parse(VALID_ACCOUNT_DOC);
    assert!(parsed.is_ok());
    if let Ok(doc) = parsed {
        assert_eq!(doc.version(), Some("1"));
        assert_eq!(doc.root.name, "document");
        assert!(validate(&doc).is_ok());
    }

    let combined = parse_and_validate(VALID_ACCOUNT_DOC);
    assert!(combined.is_ok());
}

#[test]
fn parse_reports_line_numbers_and_suggestions_for_unknown_elements_and_unquoted_attrs() {
    let typo_src = "<document version=\"1\">\n  <page title=\"T\">\n    <secton title=\"X\" />\n  </page>\n</document>";
    let err = parse(typo_src);
    assert!(err.is_err());
    if let Err(build_err) = err {
        assert_eq!(build_err.line, 3);
        assert!(build_err.message.contains("unknown element <secton>"));
        assert!(build_err.message.contains("<section>"));
    }

    let unquoted = "<document version=1></document>";
    let unquoted_err = parse(unquoted);
    assert!(unquoted_err.is_err());
    if let Err(build_err) = unquoted_err {
        assert!(build_err.message.contains("double-quoted"));
    }
}

#[test]
fn assertion_vocabulary_accepts_valid_pairs_and_rejects_typos_and_duplicates() {
    let valid_assert = r#"<document version="1">
  <page title="Status">
    <heading level="1" assert="tone accent, emphasis primary">Status</heading>
  </page>
</document>"#;
    assert!(parse_and_validate(valid_assert).is_ok());

    let bad_key = r#"<document version="1">
  <page title="Status">
    <heading level="1" assert="tonee accent">Status</heading>
  </page>
</document>"#;
    assert!(parse_and_validate(bad_key).is_err());

    let bad_val = r#"<document version="1">
  <page title="Status">
    <heading level="1" assert="tone acceent">Status</heading>
  </page>
</document>"#;
    assert!(parse_and_validate(bad_val).is_err());

    let duplicate_key = r#"<document version="1">
  <page title="Status">
    <heading level="1" assert="tone accent, tone danger">Status</heading>
  </page>
</document>"#;
    assert!(parse_and_validate(duplicate_key).is_err());
}
