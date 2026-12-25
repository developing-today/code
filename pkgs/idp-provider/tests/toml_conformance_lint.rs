use idp_provider::toml_conformance_lint::{TomlRule, lint_toml};

fn rules(doc: &str) -> Vec<TomlRule> {
    lint_toml(doc).iter().map(|f| f.rule).collect()
}

#[test]
fn clean_document_passes() {
    let doc = "title = \"ok\"\n[server]\nhost = \"localhost\"\npoint = { x = 1, y = 2 }\nwhen = 1979-05-27T07:32:00.123456Z\n";
    assert!(lint_toml(doc).is_empty(), "{:?}", lint_toml(doc));
}

#[test]
fn multiline_inline_table_rejected() {
    let doc = "point = { x = 1,\n  y = 2 }\n";
    assert_eq!(rules(doc), vec![TomlRule::MultilineInlineTable]);
}

#[test]
fn trailing_comma_inline_table_rejected() {
    let doc = "point = { x = 1, y = 2, }\n";
    assert_eq!(rules(doc), vec![TomlRule::TrailingCommaInlineTable]);
}

#[test]
fn duplicate_keys_rejected_per_scope() {
    let doc = "a = 1\n[t]\nb = 2\nb = 3\n";
    assert_eq!(rules(doc), vec![TomlRule::DuplicateKey]);
    // Same leaf key under different tables is fine.
    let ok = "[a]\nk = 1\n[b]\nk = 2\n";
    assert!(lint_toml(ok).is_empty());
}

#[test]
fn control_char_in_comment_rejected() {
    let doc = "a = 1 # bad \u{b} comment\n";
    assert_eq!(rules(doc), vec![TomlRule::ControlCharInComment]);
    // A `#` inside a string is not a comment.
    let ok = "a = \"# not a comment\"\n";
    assert!(lint_toml(ok).is_empty());
}

#[test]
fn excess_fractional_seconds_flagged() {
    let doc = "when = 1979-05-27T07:32:00.1234567Z\n";
    assert_eq!(rules(doc), vec![TomlRule::FractionalSecondPrecision]);
    let ok = "when = 1979-05-27T07:32:00.123456Z\n";
    assert!(lint_toml(ok).is_empty());
}
