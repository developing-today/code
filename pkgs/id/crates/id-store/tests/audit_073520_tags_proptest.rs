//! Property-based tests for `id_store::tags` (`TagValue`, `parse_search_query`,
//! `SearchTerm`, `SearchQueryError`, `MetaDoc`, and `is_internal_tag`).
//!
//! Covers UTF-8/binary `TagValue` round-trips and safe truncation across
//! multi-byte boundaries, structured search query parsing and fail-closed
//! rejection of malformed quoted forms, and `MetaDoc` tag mutation/transfer
//! invariants.

use id_store::tags::{
    MetaDoc, SearchQueryError, SearchTerm, TAG_DISPLAY_MAX_BYTES, TagValue, add_archive_tag,
    add_tag, get_created_time, get_modified_time, is_internal_tag, parse_search_query, set_created,
    set_modified, transfer_tags,
};
use proptest::prelude::*;

fn token_strategy() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop_oneof![b'a'..=b'z', b'0'..=b'9', Just(b'-'), Just(b'_')],
        1..=24,
    )
    .prop_map(|bytes| String::from_utf8(bytes).unwrap_or_else(|_| "tok".to_owned()))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_tag_value_string_and_bytes_roundtrip(
        s in "\\PC{0,320}",
        max_bytes in 0_usize..=TAG_DISPLAY_MAX_BYTES,
    ) {
        let tv = TagValue::from_string(s.clone());
        prop_assert!(tv.is_utf8());
        prop_assert_eq!(tv.as_str(), Some(s.as_str()));
        prop_assert_eq!(tv.as_bytes(), s.as_bytes());
        prop_assert_eq!(tv.display_lossy(), s.clone());

        let truncated = tv.display_truncated(max_bytes);
        if s.len() <= max_bytes {
            prop_assert_eq!(truncated, s.clone());
        } else {
            prop_assert!(!truncated.is_empty() || max_bytes == 0);
        }

        let raw = tv.into_bytes();
        let rebuilt = TagValue::from_bytes(raw.clone());
        prop_assert_eq!(rebuilt.as_bytes(), raw.as_slice());
    }

    #[test]
    fn prop_parse_search_query_structured_terms(
        k in token_strategy(),
        v in token_strategy(),
        lit in token_strategy(),
        bare in token_strategy(),
    ) {
        let query = format!("{k}: :{v} {k}:{v} \"{lit}\" {bare}");
        let parsed = match parse_search_query(&query) {
            Ok(t) => t,
            Err(err) => return Err(TestCaseError::fail(format!("parse_search_query failed: {err}"))),
        };
        prop_assert_eq!(
            parsed,
            vec![
                SearchTerm::KeyOnly(k.clone()),
                SearchTerm::ValueOnly(v.clone()),
                SearchTerm::KeyValue(k, v),
                SearchTerm::Literal(lit),
                SearchTerm::BareWord(bare),
            ]
        );
    }

    #[test]
    fn prop_parse_search_query_rejects_malformed_quoted_forms(
        tok in token_strategy(),
    ) {
        prop_assert_eq!(
            parse_search_query("\"\""),
            Err(SearchQueryError::EmptyQuotedLiteral)
        );
        let empty_component_query = format!("{tok}:\"\"");
        let empty_key_query = format!("\"\":{tok}");
        let unterminated_query = format!("\"{tok}");
        prop_assert!(matches!(
            parse_search_query(&empty_component_query),
            Err(SearchQueryError::EmptyQuotedComponent { .. })
        ), "expected EmptyQuotedComponent");
        prop_assert!(matches!(
            parse_search_query(&empty_key_query),
            Err(SearchQueryError::EmptyQuotedComponent { .. })
        ), "expected EmptyQuotedComponent");
        prop_assert!(matches!(
            parse_search_query(&unterminated_query),
            Err(SearchQueryError::UnterminatedQuote { .. })
        ), "expected UnterminatedQuote");
    }

    #[test]
    fn prop_meta_doc_mutations_and_transfer_invariants(
        from in token_strategy(),
        to in token_strategy(),
        key in token_strategy(),
        val in token_strategy(),
        archive_name in token_strategy(),
        hash_hex in token_strategy(),
    ) {
        prop_assume!(from != to);
        prop_assume!(key != "created" && key != "modified" && key != "archive");

        let mut doc = MetaDoc::default();
        add_tag(&mut doc, &from, &key, Some(&val), None);
        set_created(&mut doc, &from);
        let first_created = get_created_time(&doc, &from);
        prop_assert!(first_created.is_some());

        // set_created is idempotent and does not duplicate
        set_created(&mut doc, &from);
        prop_assert_eq!(get_created_time(&doc, &from), first_created);

        set_modified(&mut doc, &from);
        prop_assert!(get_modified_time(&doc, &from).is_some());

        add_archive_tag(&mut doc, &from, &archive_name, &hash_hex, "manual");
        let count_before = doc.tags.len();

        transfer_tags(&mut doc, &from, &to);
        prop_assert_eq!(doc.tags.len(), count_before);
        prop_assert!(doc.tags.iter().all(|t| t.subject != from));
        prop_assert!(doc.tags.iter().any(|t| t.subject == to && t.key == key));

        let dot_from = format!(".{from}");
        prop_assert!(is_internal_tag(&dot_from));
        prop_assert!(!is_internal_tag(&from));
    }
}
