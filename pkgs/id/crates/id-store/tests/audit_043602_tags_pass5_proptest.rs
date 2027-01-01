//! Pass 5 Batch 27 (`043602`) property-based tests for `id_store::tags`.
//!
//! Validates `TagValue` UTF-8/binary display and char-boundary truncation,
//! `parse_search_query` structured term round-trips and fail-closed rejection
//! of malformed quoted forms, and `MetaDoc` lifecycle/transfer helpers.
//!
//! Refs #4405

use id_store::tags::{
    MetaDoc, MetaLink, SearchQueryError, SearchTerm, TagValue, add_archive_tag, add_tag,
    get_created_time, get_modified_time, is_internal_tag, parse_search_query, set_created,
    set_modified, transfer_tags,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn tag_value_utf8_binary_display_and_truncation_invariants(
        text in "[a-zA-Z0-9 _.:/-]{0,64}",
        max_bytes in 0usize..=72,
        prefix in proptest::collection::vec(any::<u8>(), 0..16),
        suffix in proptest::collection::vec(any::<u8>(), 0..16),
    ) {
        let tv = TagValue::from_string(text.clone());
        prop_assert!(tv.is_utf8());
        prop_assert_eq!(tv.as_str(), Some(text.as_str()));
        prop_assert_eq!(tv.as_bytes(), text.as_bytes());
        prop_assert_eq!(format!("{tv}"), text.as_str());
        prop_assert_eq!(tv.display_lossy(), text.as_str());
        prop_assert!(tv == text.as_str());

        let truncated = tv.display_truncated(max_bytes);
        if text.len() <= max_bytes {
            prop_assert_eq!(truncated, text);
        } else {
            prop_assert!(truncated.ends_with("..."));
            let head = truncated.strip_suffix("...").unwrap_or("");
            prop_assert!(head.len() <= max_bytes);
            prop_assert!(text.is_char_boundary(head.len()));
            prop_assert_eq!(head, &text[..head.len()]);
        }

        // Inject an invalid UTF-8 byte (0xFF) so the payload is guaranteed binary.
        let mut raw = prefix;
        raw.push(0xFF);
        raw.extend(suffix);
        let expected_len = raw.len();
        let bin = TagValue::from_bytes(raw);
        prop_assert!(!bin.is_utf8());
        prop_assert!(bin.as_str().is_none());
        prop_assert_eq!(format!("{bin}"), format!("<binary {expected_len} bytes>"));
    }

    #[test]
    fn parse_search_query_roundtrip_and_malformed_rejection(
        key in "[a-z0-9_.-]{1,14}",
        val in "[a-z0-9_.-]{1,14}",
        bare in "[a-z0-9_.-]{1,14}",
        ws_count in 0usize..=6,
    ) {
        // Whitespace-only (including NBSP) always yields an empty term list.
        let ws = format!("{}{}", " \t\n".repeat(ws_count), "\u{00A0}".repeat(ws_count));
        let Ok(empty_terms) = parse_search_query(&ws) else {
            return Err(TestCaseError::fail("whitespace query unexpectedly failed"));
        };
        prop_assert!(empty_terms.is_empty());

        let query = format!("{key}:{val}\u{00A0}{key}: :{val} {bare} \"{key}:{val}\"");
        let Ok(terms) = parse_search_query(&query) else {
            return Err(TestCaseError::fail("valid structured query failed to parse"));
        };
        prop_assert_eq!(
            terms,
            vec![
                SearchTerm::KeyValue(key.clone(), val.clone()),
                SearchTerm::KeyOnly(key.clone()),
                SearchTerm::ValueOnly(val.clone()),
                SearchTerm::BareWord(bare.clone()),
                SearchTerm::Literal(format!("{key}:{val}")),
            ]
        );

        // Malformed quoted forms must fail closed.
        prop_assert_eq!(
            parse_search_query("\"\""),
            Err(SearchQueryError::EmptyQuotedLiteral)
        );
        let empty_value = matches!(
            parse_search_query(&format!("{key}:\"\"")),
            Err(SearchQueryError::EmptyQuotedComponent { .. })
        );
        prop_assert!(empty_value);
        let empty_key = matches!(
            parse_search_query(&format!("\"\":{val}")),
            Err(SearchQueryError::EmptyQuotedComponent { .. })
        );
        prop_assert!(empty_key);
        let unterminated = matches!(
            parse_search_query(&format!("\"{bare}")),
            Err(SearchQueryError::UnterminatedQuote { .. })
        );
        prop_assert!(unterminated);
    }

    #[test]
    fn meta_doc_lifecycle_archive_and_transfer_invariants(
        subj_base in "[a-z0-9_-]{1,12}",
        key in "[a-z0-9_-]{1,12}",
        val in "[a-z0-9_.-]{1,16}",
        reason in "[a-z]{1,8}",
        hash_hex in "[0-9a-f]{8,16}",
    ) {
        let subj_a = format!("{subj_base}-a");
        let subj_b = format!("{subj_base}-b");

        let dotted_key = format!(".{key}");
        prop_assert!(is_internal_tag(&dotted_key));
        prop_assert!(!is_internal_tag(&key));

        let mut doc = MetaDoc::default();
        set_created(&mut doc, &subj_a);
        let first_created = get_created_time(&doc, &subj_a);
        prop_assert!(first_created.is_some());
        set_created(&mut doc, &subj_a);
        let created_count = doc
            .tags
            .iter()
            .filter(|t| t.subject == subj_a && t.key == "created")
            .count();
        prop_assert_eq!(created_count, 1);

        set_modified(&mut doc, &subj_a);
        set_modified(&mut doc, &subj_a);
        let modified_count = doc
            .tags
            .iter()
            .filter(|t| t.subject == subj_a && t.key == "modified")
            .count();
        prop_assert_eq!(modified_count, 1);
        prop_assert!(get_modified_time(&doc, &subj_a).is_some());

        add_tag(&mut doc, &subj_a, &key, Some(&val), None);
        let archive_name = format!("{subj_a}.bak");
        add_archive_tag(&mut doc, &subj_a, &archive_name, &hash_hex, &reason);
        let archive_key = format!("archive.{reason}");
        let archive_link = MetaLink::Hash(hash_hex);
        let has_archive_tag = doc.tags.iter().any(|t| {
            t.subject == subj_a
                && t.key == archive_key
                && t.value.as_deref() == Some(archive_name.as_str())
                && t.link.as_ref() == Some(&archive_link)
        });
        prop_assert!(has_archive_tag);

        let total_before = doc.tags.len();
        transfer_tags(&mut doc, &subj_a, &subj_b);
        prop_assert_eq!(doc.tags.len(), total_before);
        prop_assert!(doc.tags.iter().all(|t| t.subject != subj_a));
        prop_assert_eq!(
            doc.tags.iter().filter(|t| t.subject == subj_b).count(),
            total_before
        );
    }
}
