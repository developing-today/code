//! Property-based audit tests for `id_store::documents`.
//!
//! Validates multi-byte UTF-8 NFC byte-length boundaries, NFD rejection at
//! arbitrary offsets, `verify_content` length-before-hash error precedence,
//! single-bit tamper detection with `iroh_blobs::Hash` parity, `serde_json`
//! and `postcard` round-trips with `deny_unknown_fields`, and exact
//! `DOCUMENT_KIND` / `REMOVAL_KIND` discriminator behavior.
//!
//! Refs #4405, #182, #195.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_store::documents::{
    DOCUMENT_KIND, DocumentError, DocumentRef, MAX_MEDIA_TYPE_BYTES, REMOVAL_KIND,
    is_document_kind, is_removal_kind,
};
use proptest::prelude::*;
use unicode_normalization::is_nfc;

proptest! {
    #[test]
    fn multibyte_utf8_nfc_boundary_enforces_byte_limit_not_char_count(
        ascii_prefix_len in 0usize..=(MAX_MEDIA_TYPE_BYTES - 2),
        body in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        // U+00E9 ('é') is NFC and 2 UTF-8 bytes.
        let mut at_limit = "a".repeat(ascii_prefix_len);
        while at_limit.len() + 2 <= MAX_MEDIA_TYPE_BYTES {
            at_limit.push('\u{00E9}');
        }
        if at_limit.len() < MAX_MEDIA_TYPE_BYTES {
            at_limit.push('z');
        }
        prop_assert_eq!(at_limit.len(), MAX_MEDIA_TYPE_BYTES);
        prop_assert!(is_nfc(&at_limit));

        let ok_doc = DocumentRef::for_bytes(&at_limit, &body);
        prop_assert!(ok_doc.is_ok());

        // Pushing one more 2-byte NFC char crosses MAX_MEDIA_TYPE_BYTES (130 bytes).
        let mut over_limit = at_limit;
        over_limit.push('\u{00E9}');
        prop_assert_eq!(over_limit.len(), MAX_MEDIA_TYPE_BYTES + 2);
        prop_assert!(is_nfc(&over_limit));

        let err = DocumentRef::for_bytes(&over_limit, &body);
        match err {
            Err(DocumentError::MediaType(msg)) => {
                let expected_len = (MAX_MEDIA_TYPE_BYTES + 2).to_string();
                prop_assert!(msg.contains(&expected_len));
            }
            other => prop_assert!(false, "expected MediaType error, got {other:?}"),
        }
    }

    #[test]
    fn nfd_combining_sequence_rejected_at_any_valid_offset(
        prefix in "[a-z0-9/+-]{0,40}",
        suffix in "[a-z0-9/+-]{0,40}",
        body in prop::collection::vec(any::<u8>(), 0..=32),
    ) {
        let nfd_media_type = format!("{prefix}e\u{0301}{suffix}");
        let nfc_media_type = format!("{prefix}\u{00E9}{suffix}");

        prop_assert!(nfd_media_type.len() <= MAX_MEDIA_TYPE_BYTES);
        prop_assert!(nfc_media_type.len() <= MAX_MEDIA_TYPE_BYTES);
        prop_assert!(!is_nfc(&nfd_media_type));
        prop_assert!(is_nfc(&nfc_media_type));

        let nfd_res = DocumentRef::for_bytes(&nfd_media_type, &body);
        prop_assert_eq!(
            nfd_res,
            Err(DocumentError::MediaType(
                "the media type is not NFC".to_owned()
            ))
        );

        let nfc_res = DocumentRef::for_bytes(&nfc_media_type, &body);
        prop_assert!(nfc_res.is_ok());
    }

    #[test]
    fn verify_content_checks_size_before_hash_on_mismatched_lengths(
        a in prop::collection::vec(any::<u8>(), 0..=256),
        b in prop::collection::vec(any::<u8>(), 0..=256),
    ) {
        prop_assume!(a.len() != b.len());

        let Ok(doc) = DocumentRef::for_bytes("application/octet-stream", &a) else {
            prop_assert!(false, "valid media type must succeed");
            return Ok(());
        };
        let Ok(named) = u64::try_from(a.len()) else {
            prop_assert!(false, "slice len fits in u64");
            return Ok(());
        };
        let Ok(actual) = u64::try_from(b.len()) else {
            prop_assert!(false, "slice len fits in u64");
            return Ok(());
        };

        let res = doc.verify_content(&b);
        prop_assert_eq!(&res, &Err(DocumentError::Size { named, actual }));

        if let Err(err) = res {
            let rendered = format!("{err}");
            prop_assert!(rendered.contains(&format!("{actual}")), "expected the asserted condition to hold");
            prop_assert!(rendered.contains(&format!("{named}")), "expected the asserted condition to hold");
        }
    }

    #[test]
    fn verify_content_detects_single_bit_flip_and_preserves_blob_hash_parity(
        body in prop::collection::vec(any::<u8>(), 1..=512),
        pos_seed in any::<usize>(),
        xor_mask in 1u8..=255u8,
    ) {
        let Ok(doc) = DocumentRef::for_bytes("text/plain", &body) else {
            prop_assert!(false, "valid media type must succeed");
            return Ok(());
        };
        prop_assert!(doc.verify_content(&body).is_ok());

        let expected_blob = iroh_blobs::Hash::from_bytes(*doc.content.as_bytes());
        prop_assert_eq!(doc.blob_hash(), expected_blob);
        let blob_hash = doc.blob_hash();
        prop_assert_eq!(blob_hash.as_bytes(), doc.content.as_bytes());

        let idx = pos_seed % body.len();
        let mut tampered = body;
        tampered[idx] ^= xor_mask;

        prop_assert_eq!(doc.verify_content(&tampered), Err(DocumentError::Hash));

        let Ok(tampered_doc) = DocumentRef::for_bytes("text/plain", &tampered) else {
            prop_assert!(false, "valid media type must succeed");
            return Ok(());
        };
        prop_assert_ne!(doc.blob_hash(), tampered_doc.blob_hash());
    }

    #[test]
    fn serde_json_and_postcard_roundtrip_and_deny_unknown_fields(
        media_type in "[a-z0-9/+.-]{1,64}",
        body in prop::collection::vec(any::<u8>(), 0..=256),
        extra_key in "[a-z_]{4,16}",
    ) {
        prop_assume!(
            extra_key != "media_type" && extra_key != "content" && extra_key != "size"
        );

        let Ok(doc) = DocumentRef::for_bytes(&media_type, &body) else {
            prop_assert!(false, "valid ASCII media type must succeed");
            return Ok(());
        };

        // JSON round-trip.
        let Ok(json_str) = serde_json::to_string(&doc) else {
            prop_assert!(false, "DocumentRef JSON serialization must succeed");
            return Ok(());
        };
        let Ok(from_json) = serde_json::from_str::<DocumentRef>(&json_str) else {
            prop_assert!(false, "DocumentRef JSON deserialization must succeed");
            return Ok(());
        };
        prop_assert_eq!(&from_json, &doc);
        prop_assert!(from_json.check().is_ok());
        prop_assert!(from_json.verify_content(&body).is_ok());

        // Unknown field injection must be rejected by #[serde(deny_unknown_fields)].
        let Ok(mut val) = serde_json::from_str::<serde_json::Value>(&json_str) else {
            prop_assert!(false, "serialized JSON must parse as Value");
            return Ok(());
        };
        if let Some(obj) = val.as_object_mut() {
            obj.insert(extra_key, serde_json::Value::Bool(true));
        }
        prop_assert!(serde_json::from_value::<DocumentRef>(val).is_err());

        // Postcard binary round-trip.
        let Ok(encoded) = postcard::to_allocvec(&doc) else {
            prop_assert!(false, "DocumentRef postcard serialization must succeed");
            return Ok(());
        };
        let Ok(from_postcard) = postcard::from_bytes::<DocumentRef>(&encoded) else {
            prop_assert!(false, "DocumentRef postcard deserialization must succeed");
            return Ok(());
        };
        prop_assert_eq!(from_postcard, doc);
    }

    #[test]
    fn kind_predicates_reject_whitespace_case_and_partial_variants(
        raw in "[A-Za-z0-9._ -]{0,32}",
    ) {
        prop_assert_eq!(is_document_kind(&raw), raw == DOCUMENT_KIND);
        prop_assert_eq!(is_removal_kind(&raw), raw == REMOVAL_KIND);
        prop_assert!(!(is_document_kind(&raw) && is_removal_kind(&raw)));

        // Padded and uppercased variants of canonical kinds must never match.
        let padded_doc = format!(" {DOCUMENT_KIND} ");
        let padded_rem = format!(" {REMOVAL_KIND} ");
        let upper_doc = DOCUMENT_KIND.to_ascii_uppercase();
        let upper_rem = REMOVAL_KIND.to_ascii_uppercase();

        prop_assert!(!is_document_kind(&padded_doc));
        prop_assert!(!is_removal_kind(&padded_rem));
        prop_assert!(!is_document_kind(&upper_doc));
        prop_assert!(!is_removal_kind(&upper_rem));
    }
}
