//! Additive property-based audit tests for `id_store::tags`.
//!
//! Focuses on pure, deterministic public surfaces in `tags.rs`:
//! - `TagValue` UTF-8 / binary / multi-byte boundary truncation invariants
//! - `TagEvent` tagged serde representation and optional-value omission
//! - `parse_search_query`, `SearchTerm`, and `SearchQueryError` composition & edge cases
//! - `MetaDoc`, `MetaTag`, `MetaLink`, and metadata helper invariants

use id_store::tags::{
    MetaDoc, MetaLink, MetaTag, SearchQueryError, SearchTerm, TAG_DISPLAY_MAX_BYTES, TagEvent,
    TagValue, add_archive_tag, add_tag, get_created_time, get_modified_time, is_internal_tag,
    now_unix, parse_search_query, set_created, set_modified, transfer_tags,
};
use proptest::prelude::*;

/// Safe non-whitespace, non-quote, non-colon token for search query composition.
fn safe_token() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._-]{1,16}"
}

/// Non-empty separator containing ASCII and multi-byte Unicode whitespace.
fn unicode_ws_sep() -> impl Strategy<Value = String> {
    proptest::collection::vec(
        prop_oneof![
            Just(' '),
            Just('\t'),
            Just('\n'),
            Just('\r'),
            Just('\u{00A0}'),
            Just('\u{2003}'),
            Just('\u{3000}'),
        ],
        1..=4,
    )
    .prop_map(|chars| chars.into_iter().collect())
}

/// Multi-byte Unicode string mixing 1-, 2-, 3-, and 4-byte UTF-8 code points.
fn multibyte_string() -> impl Strategy<Value = String> {
    proptest::collection::vec(
        prop_oneof![
            Just('a'),
            Just('z'),
            Just('é'),         // 2-byte UTF-8
            Just('Ω'),         // 2-byte UTF-8
            Just('α'),         // 2-byte UTF-8
            Just('中'),        // 3-byte UTF-8
            Just('€'),         // 3-byte UTF-8
            Just('\u{1F680}')  // 4-byte UTF-8
        ],
        0..=48,
    )
    .prop_map(|chars| chars.into_iter().collect())
}

proptest! {
    #[test]
    fn tag_value_utf8_display_and_deref_invariants(s in any::<String>()) {
        let tv = TagValue::from_string(s.clone());
        prop_assert!(tv.is_utf8());
        prop_assert_eq!(tv.as_str(), Some(s.as_str()));
        prop_assert_eq!(tv.as_bytes(), s.as_bytes());
        let deref_slice: &[u8] = &tv;
        prop_assert_eq!(deref_slice, s.as_bytes());
        prop_assert!(tv == *s);
        prop_assert_eq!(format!("{tv}"), s.clone());
        prop_assert_eq!(tv.display_lossy(), s.clone());
        prop_assert_eq!(tv.into_bytes(), s.into_bytes());
    }

    #[test]
    fn tag_value_multibyte_utf8_truncation_boundary(
        s in multibyte_string(),
        max in 0usize..=64,
    ) {
        let tv = TagValue::from_string(s.clone());
        let out = tv.display_truncated(max);
        if s.len() <= max {
            prop_assert_eq!(out, s);
        } else {
            let Some(prefix) = out.strip_suffix("...") else {
                prop_assert!(false, "truncated output must end with ellipsis");
                return Ok(());
            };
            prop_assert!(s.starts_with(prefix));
            prop_assert!(prefix.len() <= max);
            prop_assert!(prefix.len() >= max.saturating_sub(3));
        }
        prop_assert!(TAG_DISPLAY_MAX_BYTES > 0);
    }

    #[test]
    fn tag_value_continuation_bytes_truncation_and_binary_display(
        cont_len in 1usize..=64,
        max in 0usize..=64,
    ) {
        let bytes = vec![0x80u8; cont_len];
        let tv = TagValue::from_bytes(bytes.clone());
        prop_assert!(!tv.is_utf8());
        prop_assert!(tv.as_str().is_none());
        prop_assert_eq!(format!("{tv}"), format!("<binary {cont_len} bytes>"));

        let truncated = tv.display_truncated(max);
        if cont_len <= max {
            prop_assert_eq!(truncated, String::from_utf8_lossy(&bytes).into_owned());
        } else {
            // Every byte is a UTF-8 continuation byte (10xxxxxx), so the
            // boundary search walks cleanly back to index 0 without underflow.
            prop_assert_eq!(truncated, "...");
        }
    }

    #[test]
    fn tag_event_set_and_del_serde_omits_none_value(
        ns in "[a-z0-9_-]{1,16}",
        subject in "[a-zA-Z0-9._/-]{1,24}",
        key in "[a-zA-Z0-9._-]{1,16}",
        value in proptest::option::of("[a-zA-Z0-9 ._-]{0,24}"),
    ) {
        let set_ev = TagEvent::Set {
            ns: ns.clone(),
            subject: subject.clone(),
            key: key.clone(),
            value: value.clone(),
        };
        let Ok(set_json) = serde_json::to_value(&set_ev) else {
            prop_assert!(false, "TagEvent::Set serialization must succeed");
            return Ok(());
        };
        let Some(set_obj) = set_json.as_object() else {
            prop_assert!(false, "TagEvent::Set must serialize to a JSON object");
            return Ok(());
        };
        prop_assert_eq!(set_obj.get("type").and_then(|v| v.as_str()), Some("set"));
        prop_assert_eq!(set_obj.get("ns").and_then(|v| v.as_str()), Some(ns.as_str()));
        prop_assert_eq!(set_obj.get("subject").and_then(|v| v.as_str()), Some(subject.as_str()));
        prop_assert_eq!(set_obj.get("key").and_then(|v| v.as_str()), Some(key.as_str()));
        prop_assert_eq!(set_obj.contains_key("value"), value.is_some());
        if let Some(ref val) = value {
            prop_assert_eq!(set_obj.get("value").and_then(|v| v.as_str()), Some(val.as_str()));
        }

        let del_ev = TagEvent::Del {
            ns: ns.clone(),
            subject: subject.clone(),
            key: key.clone(),
            value: value.clone(),
        };
        let Ok(del_json) = serde_json::to_value(&del_ev) else {
            prop_assert!(false, "TagEvent::Del serialization must succeed");
            return Ok(());
        };
        let Some(del_obj) = del_json.as_object() else {
            prop_assert!(false, "TagEvent::Del must serialize to a JSON object");
            return Ok(());
        };
        prop_assert_eq!(del_obj.get("type").and_then(|v| v.as_str()), Some("del"));
        prop_assert_eq!(del_obj.contains_key("value"), value.is_some());
    }

    #[test]
    fn tag_event_del_all_and_transfer_serde_shape(
        ns in "[a-z0-9_-]{1,16}",
        from in "[a-zA-Z0-9._/-]{1,24}",
        to in "[a-zA-Z0-9._/-]{1,24}",
        count in 0usize..=10_000,
    ) {
        let del_all = TagEvent::DelAll {
            ns: ns.clone(),
            subject: from.clone(),
        };
        let Ok(del_all_json) = serde_json::to_value(&del_all) else {
            prop_assert!(false, "TagEvent::DelAll serialization must succeed");
            return Ok(());
        };
        let Some(del_all_obj) = del_all_json.as_object() else {
            prop_assert!(false, "TagEvent::DelAll must serialize to a JSON object");
            return Ok(());
        };
        prop_assert_eq!(del_all_obj.len(), 3);
        prop_assert_eq!(del_all_obj.get("type").and_then(|v| v.as_str()), Some("del_all"));
        prop_assert_eq!(del_all_obj.get("ns").and_then(|v| v.as_str()), Some(ns.as_str()));
        prop_assert_eq!(del_all_obj.get("subject").and_then(|v| v.as_str()), Some(from.as_str()));

        let transfer = TagEvent::Transfer {
            ns: ns.clone(),
            from: from.clone(),
            to: to.clone(),
            count,
        };
        let Ok(transfer_json) = serde_json::to_value(&transfer) else {
            prop_assert!(false, "TagEvent::Transfer serialization must succeed");
            return Ok(());
        };
        let Some(transfer_obj) = transfer_json.as_object() else {
            prop_assert!(false, "TagEvent::Transfer must serialize to a JSON object");
            return Ok(());
        };
        prop_assert_eq!(transfer_obj.len(), 5);
        prop_assert_eq!(transfer_obj.get("type").and_then(|v| v.as_str()), Some("transfer"));
        prop_assert_eq!(transfer_obj.get("from").and_then(|v| v.as_str()), Some(from.as_str()));
        prop_assert_eq!(transfer_obj.get("to").and_then(|v| v.as_str()), Some(to.as_str()));
        let expected_count = u64::try_from(count).ok();
        prop_assert_eq!(transfer_obj.get("count").and_then(|v| v.as_u64()), expected_count);
    }

    #[test]
    fn parse_search_query_never_panics_and_error_display_non_empty(input in any::<String>()) {
        if let Err(err) = parse_search_query(&input) {
            prop_assert!(!err.to_string().is_empty());
        }
    }

    #[test]
    fn parse_search_query_whitespace_only_is_empty(ws in unicode_ws_sep()) {
        prop_assert_eq!(parse_search_query(&ws), Ok(Vec::new()));
    }

    #[test]
    fn parse_search_query_multi_term_unicode_whitespace_composition(
        k1 in safe_token(),
        v1 in safe_token(),
        k2 in safe_token(),
        v2 in safe_token(),
        lit_left in safe_token(),
        lit_right in safe_token(),
        bare in safe_token(),
        sep1 in unicode_ws_sep(),
        sep2 in unicode_ws_sep(),
        sep3 in unicode_ws_sep(),
        sep4 in unicode_ws_sep(),
    ) {
        let literal_inner = format!("{lit_left} {lit_right}");
        let query = format!(
            "{k1}:{sep1}:{v1}{sep2}{k2}:{v2}{sep3}\"{literal_inner}\"{sep4}{bare}"
        );
        let parsed = parse_search_query(&query);
        prop_assert_eq!(
            parsed,
            Ok(vec![
                SearchTerm::KeyOnly(k1),
                SearchTerm::ValueOnly(v1),
                SearchTerm::KeyValue(k2, v2),
                SearchTerm::Literal(literal_inner),
                SearchTerm::BareWord(bare),
            ])
        );
    }

    #[test]
    fn parse_search_query_bare_colon_and_quoted_errors(
        tok in safe_token(),
    ) {
        prop_assert_eq!(
            parse_search_query(":"),
            Ok(vec![SearchTerm::BareWord(":".to_owned())])
        );
        prop_assert_eq!(
            parse_search_query("\"\""),
            Err(SearchQueryError::EmptyQuotedLiteral)
        );
        let empty_val = format!("{tok}:\"\"");
        prop_assert_eq!(
            parse_search_query(&empty_val),
            Err(SearchQueryError::EmptyQuotedComponent { term: empty_val })
        );
        let empty_key = format!("\"\":{tok}");
        prop_assert_eq!(
            parse_search_query(&empty_key),
            Err(SearchQueryError::EmptyQuotedComponent { term: empty_key })
        );
        let unterminated = format!("\"{tok}");
        prop_assert_eq!(
            parse_search_query(&unterminated),
            Err(SearchQueryError::UnterminatedQuote { term: unterminated })
        );
    }

    #[test]
    fn meta_doc_json_roundtrip_and_optional_field_omission(
        version in 0u32..=10,
        subject in safe_token(),
        key in safe_token(),
        value in proptest::option::of(safe_token()),
        link_choice in 0u8..=2,
        link_target in safe_token(),
        ts in 0u64..=4_000_000_000u64,
    ) {
        let link = match link_choice {
            0 => None,
            1 => Some(MetaLink::Hash(link_target.clone())),
            _ => Some(MetaLink::Name(link_target.clone())),
        };
        let doc = MetaDoc {
            version,
            tags: vec![MetaTag {
                subject: subject.clone(),
                key: key.clone(),
                value: value.clone(),
                link: link.clone(),
                created_at: ts,
                modified_at: ts,
            }],
        };
        let Ok(json) = serde_json::to_value(&doc) else {
            prop_assert!(false, "MetaDoc serialization must succeed");
            return Ok(());
        };
        let Some(tag_obj) = json
            .get("tags")
            .and_then(|t| t.as_array())
            .and_then(|arr| arr.first())
            .and_then(|v| v.as_object())
        else {
            prop_assert!(false, "serialized MetaDoc must contain one tag object");
            return Ok(());
        };
        prop_assert_eq!(tag_obj.contains_key("value"), value.is_some());
        prop_assert_eq!(tag_obj.contains_key("link"), link.is_some());

        let Ok(decoded) = serde_json::from_value::<MetaDoc>(json) else {
            prop_assert!(false, "MetaDoc deserialization must succeed");
            return Ok(());
        };
        prop_assert_eq!(decoded.version, version);
        prop_assert_eq!(decoded.tags.len(), 1);
        let Some(first) = decoded.tags.first() else {
            prop_assert!(false, "decoded MetaDoc must contain one tag");
            return Ok(());
        };
        prop_assert_eq!(&first.subject, &subject);
        prop_assert_eq!(&first.key, &key);
        prop_assert_eq!(&first.value, &value);
        prop_assert_eq!(&first.link, &link);
        prop_assert_eq!(first.created_at, ts);
        prop_assert_eq!(first.modified_at, ts);
    }

    #[test]
    fn meta_doc_multi_subject_isolation_and_transfer(
        s1 in "[a-z]{1,8}",
        s2 in "[A-Z]{1,8}",
        s3 in "[0-9]{1,8}",
        key in safe_token(),
        val in safe_token(),
    ) {
        // The generated key must not collide with the reserved
        // `created`/`modified` keys whose singleton counts are asserted.
        prop_assume!(key != "created" && key != "modified");
        let mut doc = MetaDoc::default();
        add_tag(&mut doc, &s1, &key, Some(&val), None);
        add_tag(&mut doc, &s3, &key, Some(&val), None);

        set_created(&mut doc, &s1);
        let first_created = get_created_time(&doc, &s1);
        prop_assert!(first_created.is_some());
        prop_assert!(get_created_time(&doc, &s2).is_none());

        // Calling set_created again must not duplicate the `created` tag.
        set_created(&mut doc, &s1);
        let created_count = doc
            .tags
            .iter()
            .filter(|t| t.subject == s1 && t.key == "created")
            .count();
        prop_assert_eq!(created_count, 1);

        // Calling set_modified twice retains only one `modified` tag for s1.
        set_modified(&mut doc, &s1);
        set_modified(&mut doc, &s1);
        let modified_count = doc
            .tags
            .iter()
            .filter(|t| t.subject == s1 && t.key == "modified")
            .count();
        prop_assert_eq!(modified_count, 1);
        prop_assert!(get_modified_time(&doc, &s1).is_some());

        let total_before = doc.tags.len();
        let s3_before = doc.tags.iter().filter(|t| t.subject == s3).count();
        transfer_tags(&mut doc, &s1, &s2);
        prop_assert_eq!(doc.tags.len(), total_before);
        prop_assert_eq!(doc.tags.iter().filter(|t| t.subject == s1).count(), 0);
        prop_assert!(doc.tags.iter().filter(|t| t.subject == s2).count() >= 3);
        prop_assert_eq!(doc.tags.iter().filter(|t| t.subject == s3).count(), s3_before);
    }

    #[test]
    fn meta_doc_non_numeric_timestamp_resilience_and_archive_tag(
        subject in safe_token(),
        bad_ts in "[a-zA-Z]{1,12}",
        archive_name in safe_token(),
        hash in "[0-9a-f]{8,16}",
        reason in safe_token(),
        tag_name in any::<String>(),
    ) {
        let mut doc = MetaDoc::default();
        add_tag(&mut doc, &subject, "created", Some(&bad_ts), None);
        add_tag(&mut doc, &subject, "modified", None, None);
        prop_assert_eq!(get_created_time(&doc, &subject), None);
        prop_assert_eq!(get_modified_time(&doc, &subject), None);

        add_archive_tag(&mut doc, &subject, &archive_name, &hash, &reason);
        let expected_key = format!("archive.{reason}");
        let found = doc.tags.iter().find(|t| t.subject == subject && t.key == expected_key);
        let Some(archive_tag) = found else {
            prop_assert!(false, "archive tag must be present");
            return Ok(());
        };
        prop_assert_eq!(archive_tag.value.as_deref(), Some(archive_name.as_str()));
        prop_assert_eq!(&archive_tag.link, &Some(MetaLink::Hash(hash)));

        prop_assert_eq!(is_internal_tag(&tag_name), tag_name.starts_with('.'));
        prop_assert!(now_unix() > 0);
    }
}
