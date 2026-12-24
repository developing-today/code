#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_render::assertion_vocabulary::{
    ASSERTION_VOCABULARY_VERSION, DIMENSIONS, SPACING_TOKENS, lookup_dimension, parse_assert_slot,
};

#[test]
fn assertion_vocabulary_dimensions_and_spacing_tokens_are_consistent() {
    assert_eq!(ASSERTION_VOCABULARY_VERSION, "1");
    assert!(!DIMENSIONS.is_empty());
    assert!(!SPACING_TOKENS.is_empty());

    for dim in DIMENSIONS {
        let found = lookup_dimension(dim.name).unwrap();
        assert_eq!(found.name, dim.name);
        assert!(!found.tokens.is_empty());
    }
    assert!(lookup_dimension("nonexistent-dimension-xyz").is_none());
}

#[test]
fn parse_assert_slot_parses_valid_entries_and_rejects_unknown_tokens() {
    let first = &DIMENSIONS[0];
    let spec = format!("{} {}", first.name, first.tokens[0]);
    let parsed = parse_assert_slot(&spec).unwrap();
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].dimension, first.name);
    assert_eq!(parsed[0].token, first.tokens[0]);

    let bad = parse_assert_slot("unknown-dim bogus-token");
    assert!(bad.is_err());
}
