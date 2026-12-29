#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit tests for `id_store::tags`
//! (`pkgs/id/crates/id-store/src/tags.rs`).
//!
//! Validates `TagValue` UTF-8/binary round-trips & safe UTF-8 boundary
//! truncation, `parse_search_query` canonical forms & fail-closed malformed
//! quote errors, `is_internal_tag`, and `MetaDoc` tag transfer invariants.

use id_store::tags::{
    MetaDoc, SearchQueryError, SearchTerm, TAG_DISPLAY_MAX_BYTES, TagValue, add_tag,
    is_internal_tag, parse_search_query, transfer_tags,
};
use proptest::prelude::*;

#[test]
fn parse_search_query_rejects_malformed_quoted_forms() {
    assert_eq!(TAG_DISPLAY_MAX_BYTES, 256);
    assert_eq!(
        parse_search_query(r#""""#),
        Err(SearchQueryError::EmptyQuotedLiteral)
    );
    assert!(matches!(
        parse_search_query(r#"name:"""#),
        Err(SearchQueryError::EmptyQuotedComponent { .. })
    ));
    assert!(matches!(
        parse_search_query(r#""":value"#),
        Err(SearchQueryError::EmptyQuotedComponent { .. })
    ));
    assert!(matches!(
        parse_search_query(r#""unterminated"#),
        Err(SearchQueryError::UnterminatedQuote { .. })
    ));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn tag_value_round_trips_and_truncates_safely_on_utf8(
        text in "\\PC{0,128}",
        max_len in 0_usize..64,
    ) {
        let tv = TagValue::from_string(text.clone());
        prop_assert!(tv.is_utf8());
        prop_assert_eq!(tv.as_str(), Some(text.as_str()));
        prop_assert_eq!(tv.as_bytes(), text.as_bytes());
        prop_assert_eq!(tv.display_lossy(), text.clone());

        let truncated = tv.display_truncated(max_len);
        prop_assert!(std::str::from_utf8(truncated.as_bytes()).is_ok());
        prop_assert_eq!(tv.into_bytes(), text.into_bytes());
    }

    #[test]
    fn parse_search_query_parses_key_value_and_bare_terms(
        key in "[a-z]{1,10}",
        val in "[a-z0-9]{1,10}",
        bare in "[a-z]{1,10}",
    ) {
        let q = format!("{key}: :{val} {key}:{val} {bare}");
        let parsed = parse_search_query(&q).unwrap();
        prop_assert_eq!(
            parsed,
            vec![
                SearchTerm::KeyOnly(key.clone()),
                SearchTerm::ValueOnly(val.clone()),
                SearchTerm::KeyValue(key, val),
                SearchTerm::BareWord(bare),
            ]
        );
    }

    #[test]
    fn internal_tag_and_meta_doc_transfer_preserve_tag_count(
        from in "[a-z]{1,8}",
        to in "[a-z]{1,8}",
        other in "z[a-z]{1,8}",
        n_from in 1_usize..=5,
        n_other in 0_usize..=4,
    ) {
        let dot_from = format!(".{from}");
        prop_assert!(is_internal_tag(&dot_from));
        prop_assert!(!is_internal_tag(&from));

        let mut doc = MetaDoc::default();
        for i in 0..n_from {
            add_tag(&mut doc, &from, &format!("k{i}"), Some("v"), None);
        }
        for i in 0..n_other {
            add_tag(&mut doc, &other, &format!("ok{i}"), None, None);
        }

        let before_total = doc.tags.len();
        transfer_tags(&mut doc, &from, &to);
        prop_assert_eq!(doc.tags.len(), before_total);

        if from != to {
            prop_assert!(!doc.tags.iter().any(|t| t.subject == from));
            let moved_count = doc.tags.iter().filter(|t| t.subject == to).count();
            prop_assert!(moved_count >= n_from);
        }
        if other != from && other != to {
            let other_count = doc.tags.iter().filter(|t| t.subject == other).count();
            prop_assert_eq!(other_count, n_other);
        }
    }
}
