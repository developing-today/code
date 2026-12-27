#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit tests for `id_store::documents` (run 024649).
//!
//! Covers media-type NFC/length validation, content length-before-hash
//! verification, BLAKE3/iroh-blobs hash equivalence, event kind predicates,
//! and strict `serde(deny_unknown_fields)` JSON roundtrips.

use id_store::documents::{
    DOCUMENT_KIND, DocumentError, DocumentRef, MAX_MEDIA_TYPE_BYTES, REMOVAL_KIND,
    is_document_kind, is_removal_kind,
};
use proptest::prelude::*;

fn valid_ascii_media_type() -> impl Strategy<Value = String> {
    proptest::string::string_regex("[a-z0-9][a-z0-9/+._-]{0,63}").unwrap()
}

proptest! {
    #[test]
    fn for_bytes_roundtrips_verify_and_matches_iroh_blob_hash(
        media_type in valid_ascii_media_type(),
        bytes in proptest::collection::vec(any::<u8>(), 0..512),
    ) {
        let doc = DocumentRef::for_bytes(&media_type, &bytes).unwrap();
        prop_assert_eq!(doc.media_type.as_str(), media_type.as_str());
        prop_assert_eq!(doc.size, bytes.len() as u64);
        prop_assert_eq!(doc.check(), Ok(()));
        prop_assert_eq!(doc.verify_content(&bytes), Ok(()));
        prop_assert_eq!(doc.blob_hash(), iroh_blobs::Hash::new(&bytes));
        let blob_hash = doc.blob_hash();
        prop_assert_eq!(blob_hash.as_bytes(), doc.content.as_bytes());
    }

    #[test]
    fn verify_content_checks_size_before_hash_on_any_length_mismatch(
        media_type in valid_ascii_media_type(),
        bytes in proptest::collection::vec(any::<u8>(), 0..256),
        other in proptest::collection::vec(any::<u8>(), 0..256),
    ) {
        prop_assume!(bytes.len() != other.len());
        let doc = DocumentRef::for_bytes(&media_type, &bytes).unwrap();
        prop_assert_eq!(
            doc.verify_content(&other),
            Err(DocumentError::Size {
                named: bytes.len() as u64,
                actual: other.len() as u64,
            })
        );
    }

    #[test]
    fn verify_content_rejects_single_bit_flip_with_hash_error(
        media_type in valid_ascii_media_type(),
        bytes in proptest::collection::vec(any::<u8>(), 1..256),
        flip_idx in any::<prop::sample::Index>(),
        mask in 1u8..=u8::MAX,
    ) {
        let doc = DocumentRef::for_bytes(&media_type, &bytes).unwrap();
        let mut mutated = bytes.clone();
        let idx = flip_idx.index(mutated.len());
        mutated[idx] ^= mask;
        prop_assert_eq!(doc.verify_content(&mutated), Err(DocumentError::Hash));
    }

    #[test]
    fn media_type_length_boundary_is_enforced_at_max_media_type_bytes(
        ch in b'a'..=b'z',
        extra in 1usize..=64,
    ) {
        let exact: String = std::iter::repeat_n(ch as char, MAX_MEDIA_TYPE_BYTES).collect();
        prop_assert!(DocumentRef::for_bytes(&exact, b"ok").is_ok());

        let too_long: String =
            std::iter::repeat_n(ch as char, MAX_MEDIA_TYPE_BYTES + extra).collect();
        prop_assert!(matches!(
            DocumentRef::for_bytes(&too_long, b"ok"),
            Err(DocumentError::MediaType(_))
        ));
    }

    #[test]
    fn non_nfc_media_type_is_always_rejected(
        prefix in proptest::string::string_regex("[a-z]{0,16}").unwrap(),
        suffix in proptest::string::string_regex("[a-z]{0,16}").unwrap(),
    ) {
        // ASCII 'e' + U+0301 COMBINING ACUTE ACCENT is NFD, never NFC.
        let mut nfd = prefix.clone();
        nfd.push('e');
        nfd.push('\u{0301}');
        nfd.push_str(&suffix);
        prop_assert!(matches!(
            DocumentRef::for_bytes(&nfd, b"payload"),
            Err(DocumentError::MediaType(_))
        ));
    }

    #[test]
    fn document_ref_json_roundtrip_and_deny_unknown_fields(
        media_type in valid_ascii_media_type(),
        bytes in proptest::collection::vec(any::<u8>(), 0..128),
    ) {
        let doc = DocumentRef::for_bytes(&media_type, &bytes).unwrap();
        let json = serde_json::to_string(&doc).unwrap();
        let decoded: DocumentRef = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(decoded, doc);

        let mut value: serde_json::Value = serde_json::from_str(&json).unwrap();
        value
            .as_object_mut()
            .unwrap()
            .insert("unexpected_extra_field".to_owned(), serde_json::json!(true));
        let with_unknown = serde_json::to_string(&value).unwrap();
        prop_assert!(serde_json::from_str::<DocumentRef>(&with_unknown).is_err());
    }

    #[test]
    fn kind_predicates_match_only_exact_constants(kind in ".*") {
        prop_assert_eq!(is_document_kind(&kind), kind == DOCUMENT_KIND);
        prop_assert_eq!(is_removal_kind(&kind), kind == REMOVAL_KIND);
        prop_assert!(!(is_document_kind(&kind) && is_removal_kind(&kind)));
    }
}
