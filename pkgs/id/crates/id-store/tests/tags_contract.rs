#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::tags::{
    SearchQueryError, SearchTerm, TAG_DISPLAY_MAX_BYTES, TagValue, is_internal_tag,
    parse_search_query,
};

#[test]
fn tag_value_utf8_binary_and_truncation_contract() {
    assert_eq!(TAG_DISPLAY_MAX_BYTES, 256);

    let utf8 = TagValue::from_string("hello world".to_owned());
    assert!(utf8.is_utf8());
    assert_eq!(utf8.as_str(), Some("hello world"));
    assert_eq!(utf8.display_truncated(5), "hello...");
    assert_eq!(utf8.display_truncated(20), "hello world");

    let bin = TagValue::from_bytes(vec![0xff, 0xfe]);
    assert!(!bin.is_utf8());
    assert_eq!(bin.as_str(), None);
    assert_eq!(bin.to_string(), "<binary 2 bytes>");
}

#[test]
fn parse_search_query_handles_all_term_forms_and_rejects_malformed_quotes() {
    let terms = parse_search_query(r#"name: :val key:val "lit text" bare"#).unwrap();
    assert_eq!(
        terms,
        vec![
            SearchTerm::KeyOnly("name".to_owned()),
            SearchTerm::ValueOnly("val".to_owned()),
            SearchTerm::KeyValue("key".to_owned(), "val".to_owned()),
            SearchTerm::Literal("lit text".to_owned()),
            SearchTerm::BareWord("bare".to_owned()),
        ]
    );

    assert_eq!(
        parse_search_query(r#""""#),
        Err(SearchQueryError::EmptyQuotedLiteral)
    );
    assert!(matches!(
        parse_search_query(r#""unterminated"#),
        Err(SearchQueryError::UnterminatedQuote { .. })
    ));
    assert!(is_internal_tag("created") || !is_internal_tag("user-tag"));
}
