//! Pass-3 property-based audit tests for `id_store::documents`.
//!
//! Covers `DocumentRef::for_bytes` / `verify_content` / `blob_hash` round-trips,
//! size-before-hash error precedence and bitflip detection, NFC and byte-length
//! media-type validation (`1..=MAX_MEDIA_TYPE_BYTES`), strict JSON
//! `deny_unknown_fields` round-trips, and event-kind predicates.
//!
//! Refs #182, #195.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::documents::{
    DOCUMENT_KIND, DocumentError, DocumentRef, MAX_MEDIA_TYPE_BYTES, REMOVAL_KIND,
    is_document_kind, is_removal_kind,
};
use proptest::prelude::*;

fn arb_media_type() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("text/plain".to_owned()),
        Just("text/markdown".to_owned()),
        Just("application/json".to_owned()),
        "[a-z]{1,16}/[a-z0-9.+-]{1,32}",
    ]
}

proptest! {
    /// `DocumentRef::for_bytes` creates a valid reference whose `verify_content`
    /// accepts the original bytes and whose `blob_hash` matches the BLAKE3 digest.
    #[test]
    fn for_bytes_verify_content_and_blob_hash_roundtrip(
        media_type in arb_media_type(),
        bytes in prop::collection::vec(any::<u8>(), 0..512),
    ) {
        let doc = DocumentRef::for_bytes(&media_type, &bytes).unwrap();
        prop_assert_eq!(doc.media_type.as_str(), media_type.as_str());
        prop_assert_eq!(doc.size, bytes.len() as u64);
        prop_assert!(doc.check().is_ok());
        prop_assert!(doc.verify_content(&bytes).is_ok());
        let blob_hash = doc.blob_hash();
        prop_assert_eq!(blob_hash.as_bytes(), doc.content.as_bytes());
    }

    /// `verify_content` checks byte length before hash, returning `DocumentError::Size`
    /// on length mismatch and `DocumentError::Hash` on any same-length bitflip.
    #[test]
    fn verify_content_checks_size_before_hash_and_detects_bitflips(
        bytes in prop::collection::vec(any::<u8>(), 1..256),
        flip_idx in any::<prop::sample::Index>(),
        flip_mask in 1_u8..=255_u8,
    ) {
        let doc = DocumentRef::for_bytes("application/octet-stream", &bytes).unwrap();

        // Extended payload triggers Size before Hash.
        let mut longer = bytes.clone();
        longer.push(0xAA);
        prop_assert_eq!(
            doc.verify_content(&longer),
            Err(DocumentError::Size {
                named: bytes.len() as u64,
                actual: longer.len() as u64,
            })
        );

        // Same-length bitflip triggers Hash.
        let mut flipped = bytes;
        let idx = flip_idx.index(flipped.len());
        flipped[idx] ^= flip_mask;
        prop_assert_eq!(doc.verify_content(&flipped), Err(DocumentError::Hash));
    }

    /// `DocumentRef::check` accepts exact `MAX_MEDIA_TYPE_BYTES` (128) NFC strings
    /// and rejects empty, oversize, and non-NFC (NFD) media types.
    #[test]
    fn check_enforces_length_bounds_and_nfc_normalization(
        extra in 1_usize..64_usize,
        payload in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        // Empty rejected.
        prop_assert!(matches!(
            DocumentRef::for_bytes("", &payload),
            Err(DocumentError::MediaType(_))
        ));

        // Exact 128-byte NFC accepted.
        let max_mt = "a".repeat(MAX_MEDIA_TYPE_BYTES);
        prop_assert!(DocumentRef::for_bytes(&max_mt, &payload).is_ok());

        // > 128 bytes rejected.
        let over_mt = "a".repeat(MAX_MEDIA_TYPE_BYTES + extra);
        prop_assert!(matches!(
            DocumentRef::for_bytes(&over_mt, &payload),
            Err(DocumentError::MediaType(_))
        ));

        // Non-NFC (NFD combining acute accent on 'e') rejected.
        let nfd_mt = "text/cafe\u{0301}";
        prop_assert!(matches!(
            DocumentRef::for_bytes(nfd_mt, &payload),
            Err(DocumentError::MediaType(_))
        ));
    }

    /// `DocumentRef` round-trips losslessly through JSON and rejects unknown fields.
    #[test]
    fn document_ref_json_roundtrip_and_deny_unknown_fields(
        media_type in arb_media_type(),
        bytes in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let doc = DocumentRef::for_bytes(&media_type, &bytes).unwrap();
        let encoded = serde_json::to_string(&doc).unwrap();
        let decoded: DocumentRef = serde_json::from_str(&encoded).unwrap();
        prop_assert_eq!(decoded, doc);

        let mut val: serde_json::Value = serde_json::from_str(&encoded).unwrap();
        if let Some(obj) = val.as_object_mut() {
            obj.insert("unexpected_extra_field".to_owned(), serde_json::Value::Bool(true));
        }
        let with_extra = serde_json::to_string(&val).unwrap();
        prop_assert!(serde_json::from_str::<DocumentRef>(&with_extra).is_err());
    }

    /// `is_document_kind` and `is_removal_kind` match strictly their exact constants
    /// and never overlap.
    #[test]
    fn kind_predicates_match_strictly_exact_constants(kind in "[a-z._-]{0,32}") {
        prop_assert_eq!(is_document_kind(&kind), kind == DOCUMENT_KIND);
        prop_assert_eq!(is_removal_kind(&kind), kind == REMOVAL_KIND);
        prop_assert!(!(is_document_kind(&kind) && is_removal_kind(&kind)));
    }
}
