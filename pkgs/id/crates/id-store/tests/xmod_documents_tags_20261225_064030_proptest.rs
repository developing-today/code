//! Cross-module property-based tests for `id_store::documents` and
//! `id_store::tags` (Refs #4405).
//!
//! Exercises `DocumentRef` content hashing, size/hash verification, media-type
//! length and NFC validation, `deny_unknown_fields` serde invariants, `TagValue`
//! UTF-8 / binary display and char-boundary-safe truncation, and cross-module
//! document-to-tag metadata bindings (`TagEvent` serialization and display bounds).

use id_store::documents::{
    DOCUMENT_KIND, DocumentError, DocumentRef, MAX_MEDIA_TYPE_BYTES, REMOVAL_KIND,
    is_document_kind, is_removal_kind,
};
use id_store::tags::{TAG_DISPLAY_MAX_BYTES, TagEvent, TagValue};
use proptest::prelude::*;

fn valid_media_type() -> impl Strategy<Value = String> {
    ("[a-z][a-z0-9.+-]{0,20}", "[a-z][a-z0-9.+-]{0,30}")
        .prop_map(|(top, sub)| format!("{top}/{sub}"))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_document_ref_for_bytes_verify_content_and_blob_hash_parity(
        media_type in valid_media_type(),
        body in prop::collection::vec(any::<u8>(), 0..256),
        flip_idx in any::<usize>(),
        extra_byte in any::<u8>(),
    ) {
        let doc = DocumentRef::for_bytes(&media_type, &body)
            .map_err(|err| TestCaseError::fail(format!("for_bytes failed: {err}")))?;
        prop_assert!(doc.check().is_ok());
        prop_assert!(doc.verify_content(&body).is_ok());

        let expected_size = u64::try_from(body.len())
            .map_err(|err| TestCaseError::fail(format!("len conversion: {err}")))?;
        prop_assert_eq!(doc.size, expected_size);
        prop_assert_eq!(doc.media_type.as_str(), media_type.as_str());
        prop_assert_eq!(doc.blob_hash(), iroh_blobs::Hash::new(&body));

        // Length mismatch must fail with DocumentError::Size before hash comparison.
        let mut longer = body.clone();
        longer.push(extra_byte);
        let longer_size = u64::try_from(longer.len())
            .map_err(|err| TestCaseError::fail(format!("longer len conversion: {err}")))?;
        prop_assert_eq!(
            doc.verify_content(&longer),
            Err(DocumentError::Size {
                named: expected_size,
                actual: longer_size,
            })
        );

        // Same length with one bit flipped must fail with DocumentError::Hash.
        if !body.is_empty() {
            let mut mutated = body;
            let idx = flip_idx % mutated.len();
            mutated[idx] ^= 0x01;
            prop_assert_eq!(doc.verify_content(&mutated), Err(DocumentError::Hash));
        }
    }

    #[test]
    fn prop_document_ref_media_type_bounds_nfc_and_kind_predicates(
        prefix in "[a-z]{0,20}",
        oversize in (MAX_MEDIA_TYPE_BYTES + 1)..=(MAX_MEDIA_TYPE_BYTES + 64),
        arbitrary_kind in "[a-z0-9._-]{0,32}",
    ) {
        // Empty media type is rejected.
        prop_assert!(matches!(
            DocumentRef::for_bytes("", b"payload"),
            Err(DocumentError::MediaType(_))
        ));

        // Exact maximum length (128 bytes) is accepted; 129+ bytes is rejected.
        let exact_max = "a".repeat(MAX_MEDIA_TYPE_BYTES);
        prop_assert!(DocumentRef::for_bytes(&exact_max, b"payload").is_ok());

        let too_long = "a".repeat(oversize);
        prop_assert!(matches!(
            DocumentRef::for_bytes(&too_long, b"payload"),
            Err(DocumentError::MediaType(_))
        ));

        // NFD decomposed 'e' + U+0301 must be rejected while NFC U+00E9 is accepted.
        let nfd = format!("{prefix}e\u{0301}");
        let nfc = format!("{prefix}\u{00e9}");
        prop_assert!(matches!(
            DocumentRef::for_bytes(&nfd, b"payload"),
            Err(DocumentError::MediaType(_))
        ));
        prop_assert!(DocumentRef::for_bytes(&nfc, b"payload").is_ok());

        // Event kind predicates are exact and mutually exclusive.
        prop_assert!(is_document_kind(DOCUMENT_KIND));
        prop_assert!(!is_removal_kind(DOCUMENT_KIND));
        prop_assert!(is_removal_kind(REMOVAL_KIND));
        prop_assert!(!is_document_kind(REMOVAL_KIND));
        prop_assert_eq!(is_document_kind(&arbitrary_kind), arbitrary_kind == DOCUMENT_KIND);
        prop_assert_eq!(is_removal_kind(&arbitrary_kind), arbitrary_kind == REMOVAL_KIND);
        prop_assert!(!(is_document_kind(&arbitrary_kind) && is_removal_kind(&arbitrary_kind)));
    }

    #[test]
    fn prop_document_ref_serde_roundtrip_and_deny_unknown_fields(
        media_type in valid_media_type(),
        body in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let doc = DocumentRef::for_bytes(&media_type, &body)
            .map_err(|err| TestCaseError::fail(format!("for_bytes failed: {err}")))?;
        let encoded = serde_json::to_string(&doc)
            .map_err(|err| TestCaseError::fail(format!("serialize DocumentRef: {err}")))?;
        let decoded: DocumentRef = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(format!("deserialize DocumentRef: {err}")))?;
        prop_assert_eq!(&decoded, &doc);
        prop_assert!(decoded.verify_content(&body).is_ok());

        // Injecting an unknown JSON field must fail under #[serde(deny_unknown_fields)].
        let mut obj: serde_json::Map<String, serde_json::Value> = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(format!("parse json map: {err}")))?;
        obj.insert(String::from("unexpected_field"), serde_json::Value::Bool(true));
        let tampered = serde_json::to_string(&obj)
            .map_err(|err| TestCaseError::fail(format!("serialize tampered map: {err}")))?;
        prop_assert!(serde_json::from_str::<DocumentRef>(&tampered).is_err());
    }

    #[test]
    fn prop_tag_value_utf8_display_and_equality_invariants(
        text in "\\PC{0,96}",
    ) {
        let tv = TagValue::from_string(text.clone());
        let from_ref = TagValue::from(text.as_str());
        prop_assert_eq!(&tv, &from_ref);
        prop_assert!(tv.is_utf8());
        prop_assert_eq!(tv.as_str(), Some(text.as_str()));
        prop_assert_eq!(tv.as_bytes(), text.as_bytes());
        prop_assert_eq!(&*tv, text.as_bytes());
        prop_assert_eq!(tv.display_lossy(), text.clone());
        prop_assert_eq!(format!("{tv}"), text.clone());
        prop_assert!(tv == text.as_str());
        prop_assert!(tv == *text);

        let tv_json = serde_json::to_string(&tv)
            .map_err(|err| TestCaseError::fail(format!("serialize TagValue: {err}")))?;
        let str_json = serde_json::to_string(&text)
            .map_err(|err| TestCaseError::fail(format!("serialize str: {err}")))?;
        prop_assert_eq!(tv_json, str_json);
        prop_assert_eq!(tv.into_bytes(), text.into_bytes());
    }

    #[test]
    fn prop_tag_value_binary_display_and_safe_utf8_truncation(
        prefix in prop::collection::vec(any::<u8>(), 0..32),
        suffix in prop::collection::vec(any::<u8>(), 0..32),
        utf8_text in "[a-z\u{00e9}\u{2603}\u{1f980}]{0,40}",
        max_bytes in 0usize..64usize,
    ) {
        // Invalid UTF-8 bytes display as `<binary N bytes>` and report is_utf8() == false.
        let mut raw = prefix;
        raw.extend_from_slice(&[0xFF, 0xFE]);
        raw.extend_from_slice(&suffix);
        let bin_tv = TagValue::from_bytes(raw.clone());
        prop_assert!(!bin_tv.is_utf8());
        prop_assert!(bin_tv.as_str().is_none());
        prop_assert_eq!(format!("{bin_tv}"), format!("<binary {} bytes>", raw.len()));

        // Truncating multi-byte UTF-8 never panics and always respects UTF-8 boundaries.
        let utf8_tv = TagValue::from_string(utf8_text.clone());
        let truncated = utf8_tv.display_truncated(max_bytes);
        if utf8_text.len() <= max_bytes {
            prop_assert_eq!(truncated, utf8_text);
        } else {
            prop_assert!(truncated.ends_with("..."));
            let head = truncated
                .strip_suffix("...")
                .ok_or_else(|| TestCaseError::fail(String::from("missing ellipsis suffix")))?;
            prop_assert!(head.len() <= max_bytes);
            prop_assert!(utf8_text.starts_with(head));
        }
    }

    #[test]
    fn prop_document_ref_and_tag_value_cross_module_binding(
        media_type in valid_media_type(),
        body in prop::collection::vec(any::<u8>(), 0..128),
        ns in "[a-z]{3,10}",
        key in "[a-z_]{2,16}",
        include_value in any::<bool>(),
    ) {
        let doc = DocumentRef::for_bytes(&media_type, &body)
            .map_err(|err| TestCaseError::fail(format!("for_bytes failed: {err}")))?;
        let subject_str = format!("{}", doc.blob_hash());

        // Any valid DocumentRef media_type (<= 128 bytes) fits untruncated inside TAG_DISPLAY_MAX_BYTES (256).
        let mt_tv = TagValue::from(doc.media_type.as_str());
        prop_assert!(mt_tv.len() <= MAX_MEDIA_TYPE_BYTES);
        prop_assert!(MAX_MEDIA_TYPE_BYTES <= TAG_DISPLAY_MAX_BYTES);
        prop_assert_eq!(mt_tv.display_truncated(TAG_DISPLAY_MAX_BYTES), doc.media_type.clone());

        let value = if include_value {
            Some(doc.media_type.clone())
        } else {
            None
        };
        let set_event = TagEvent::Set {
            ns: ns.clone(),
            subject: subject_str.clone(),
            key: key.clone(),
            value,
        };
        let encoded = serde_json::to_string(&set_event)
            .map_err(|err| TestCaseError::fail(format!("serialize TagEvent::Set: {err}")))?;
        let parsed: serde_json::Value = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(format!("parse TagEvent::Set: {err}")))?;
        prop_assert_eq!(parsed.get("type").and_then(serde_json::Value::as_str), Some("set"));
        prop_assert_eq!(parsed.get("ns").and_then(serde_json::Value::as_str), Some(ns.as_str()));
        prop_assert_eq!(
            parsed.get("subject").and_then(serde_json::Value::as_str),
            Some(subject_str.as_str())
        );
        prop_assert_eq!(parsed.get("key").and_then(serde_json::Value::as_str), Some(key.as_str()));
        if include_value {
            prop_assert_eq!(
                parsed.get("value").and_then(serde_json::Value::as_str),
                Some(doc.media_type.as_str())
            );
        } else {
            prop_assert!(parsed.get("value").is_none());
        }

        let del_all = TagEvent::DelAll {
            ns,
            subject: subject_str,
        };
        let del_json = serde_json::to_string(&del_all)
            .map_err(|err| TestCaseError::fail(format!("serialize TagEvent::DelAll: {err}")))?;
        prop_assert!(del_json.contains("\"type\":\"del_all\""));
    }
}
