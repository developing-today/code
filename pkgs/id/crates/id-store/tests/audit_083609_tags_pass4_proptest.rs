#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for `id_store::tags` (`TagValue`, `parse_search_query`,
//! and `MetaDoc` legacy metadata helpers).
//!
//! Pass 4 audit (`083609`), `Refs #4405`.

use id_store::tags::{
    MetaDoc, MetaLink, SearchQueryError, SearchTerm, TAG_DISPLAY_MAX_BYTES, TagValue,
    add_archive_tag, add_tag, get_created_time, get_modified_time, is_internal_tag,
    parse_search_query, set_created, set_modified, transfer_tags,
};
use proptest::prelude::*;

fn safe_token() -> impl Strategy<Value = String> {
    "[A-Za-z0-9_./-]{1,24}"
}

proptest! {
    #[test]
    fn prop_tag_value_utf8_roundtrip_and_traits(s in ".*") {
        let tv = TagValue::from_string(s.clone());
        prop_assert!(tv.is_utf8());
        prop_assert_eq!(tv.as_str(), Some(s.as_str()));
        prop_assert_eq!(tv.as_bytes(), s.as_bytes());
        prop_assert_eq!(&*tv, s.as_bytes());
        prop_assert_eq!(tv.as_ref(), s.as_bytes());
        prop_assert_eq!(tv.display_lossy(), s.as_str());
        prop_assert_eq!(format!("{tv}"), s.as_str());
        prop_assert!(tv == *s.as_str());
        prop_assert!(tv == s.as_str());
        prop_assert_eq!(&TagValue::from(s.as_str()), &tv);
        prop_assert_eq!(&TagValue::from(s.clone()), &tv);

        let json = serde_json::to_string(&tv).unwrap();
        let expected_json = serde_json::to_string(&s).unwrap();
        prop_assert_eq!(json, expected_json);
        prop_assert_eq!(tv.into_bytes(), s.into_bytes());
    }

    #[test]
    fn prop_tag_value_arbitrary_bytes_and_truncation_never_panic(
        bytes in proptest::collection::vec(any::<u8>(), 0..512),
        max in 0usize..520,
    ) {
        let tv = TagValue::from_bytes(bytes.clone());
        prop_assert_eq!(tv.is_utf8(), tv.as_str().is_some());
        prop_assert_eq!(tv.as_bytes(), bytes.as_slice());

        let formatted = format!("{tv}");
        if std::str::from_utf8(&bytes).is_err() {
            prop_assert_eq!(formatted, format!("<binary {} bytes>", bytes.len()));
        }

        let truncated = tv.display_truncated(max);
        if bytes.len() <= max {
            prop_assert_eq!(truncated, tv.display_lossy());
        } else {
            prop_assert!(truncated.ends_with("..."));
        }

        let default_trunc = tv.display_truncated(TAG_DISPLAY_MAX_BYTES);
        if bytes.len() > TAG_DISPLAY_MAX_BYTES {
            prop_assert!(default_trunc.ends_with("..."));
        }
    }

    #[test]
    fn prop_parse_search_query_whitespace_only_is_empty(
        ws in "[ \t\n\r\u{00A0}]{0,24}"
    ) {
        let parsed = parse_search_query(&ws).unwrap();
        prop_assert!(parsed.is_empty());
    }

    #[test]
    fn prop_parse_search_query_structured_forms(
        k in safe_token(),
        v in safe_token(),
        w in safe_token(),
    ) {
        let key_only = format!("{k}:");
        prop_assert_eq!(
            parse_search_query(&key_only).unwrap(),
            vec![SearchTerm::KeyOnly(k.clone())]
        );

        let val_only = format!(":{v}");
        prop_assert_eq!(
            parse_search_query(&val_only).unwrap(),
            vec![SearchTerm::ValueOnly(v.clone())]
        );

        let pair = format!("{k}:{v}");
        prop_assert_eq!(
            parse_search_query(&pair).unwrap(),
            vec![SearchTerm::KeyValue(k.clone(), v.clone())]
        );

        let literal = format!("\"{w}\"");
        prop_assert_eq!(
            parse_search_query(&literal).unwrap(),
            vec![SearchTerm::Literal(w.clone())]
        );

        prop_assert_eq!(
            parse_search_query(&w).unwrap(),
            vec![SearchTerm::BareWord(w)]
        );

        // Quoted components containing colons and spaces.
        let quoted_pair = format!("\"{k}:x\":\"y:{v}\"");
        prop_assert_eq!(
            parse_search_query(&quoted_pair).unwrap(),
            vec![SearchTerm::KeyValue(format!("{k}:x"), format!("y:{v}"))]
        );
    }

    #[test]
    fn prop_parse_search_query_rejects_malformed_quoted_forms(
        token in safe_token(),
    ) {
        prop_assert_eq!(
            parse_search_query("\"\""),
            Err(SearchQueryError::EmptyQuotedLiteral)
        );
        prop_assert!(!SearchQueryError::EmptyQuotedLiteral.to_string().is_empty());

        let empty_val = format!("{token}:\"\"");
        prop_assert_eq!(
            parse_search_query(&empty_val),
            Err(SearchQueryError::EmptyQuotedComponent { term: empty_val.clone() })
        );

        let empty_key = format!("\"\":{token}");
        prop_assert_eq!(
            parse_search_query(&empty_key),
            Err(SearchQueryError::EmptyQuotedComponent { term: empty_key.clone() })
        );

        let unterminated = format!("\"{token}");
        prop_assert_eq!(
            parse_search_query(&unterminated),
            Err(SearchQueryError::UnterminatedQuote { term: unterminated })
        );
    }

    #[test]
    fn prop_parse_search_query_arbitrary_unicode_never_panics(input in ".*") {
        let res = parse_search_query(&input);
        if let Err(err) = res {
            prop_assert!(!err.to_string().is_empty());
        }
    }

    #[test]
    fn prop_meta_doc_helpers_and_json_roundtrip(
        subj_a in safe_token(),
        subj_b in safe_token(),
        key in safe_token(),
        val in proptest::option::of(safe_token()),
        hash in "[0-9a-f]{8,64}",
        reason in safe_token(),
    ) {
        prop_assume!(subj_a != subj_b);
        prop_assert_eq!(is_internal_tag(&format!(".{key}")), true);
        prop_assert_eq!(is_internal_tag(&format!("a{key}")), false);

        let mut doc = MetaDoc::default();
        add_tag(
            &mut doc,
            &subj_a,
            &key,
            val.as_deref(),
            Some(MetaLink::Name(subj_b.clone())),
        );
        set_created(&mut doc, &subj_a);
        let c1 = get_created_time(&doc, &subj_a);
        prop_assert!(c1.is_some());
        set_created(&mut doc, &subj_a);
        prop_assert_eq!(get_created_time(&doc, &subj_a), c1);

        set_modified(&mut doc, &subj_a);
        set_modified(&mut doc, &subj_a);
        let mod_count = doc
            .tags
            .iter()
            .filter(|t| t.subject == subj_a && t.key == "modified")
            .count();
        prop_assert_eq!(mod_count, 1);
        prop_assert!(get_modified_time(&doc, &subj_a).is_some());

        add_archive_tag(&mut doc, &subj_a, "archive.bin", &hash, &reason);
        let before_total = doc.tags.len();
        transfer_tags(&mut doc, &subj_a, &subj_b);
        prop_assert_eq!(doc.tags.len(), before_total);
        prop_assert!(doc.tags.iter().all(|t| t.subject == subj_b));

        let json = serde_json::to_string(&doc).unwrap();
        let decoded: MetaDoc = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(decoded.version, doc.version);
        prop_assert_eq!(decoded.tags.len(), doc.tags.len());
    }
}
