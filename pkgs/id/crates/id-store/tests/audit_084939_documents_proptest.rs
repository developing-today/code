#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
//! Property-based audit tests for `id_store::documents` (run 084939).
//!
//! Covers `DocumentRef::for_bytes`, `check` media-type length and NFC bounds,
//! `verify_content` size-before-hash verification, `blob_hash` byte identity,
//! `is_document_kind` / `is_removal_kind` predicates, and strict serde
//! round-tripping (`#[serde(deny_unknown_fields)]`).
//!
//! Refs #182, #195, #20785.

use id_store::documents::{
    DOCUMENT_KIND, DocumentError, DocumentRef, MAX_MEDIA_TYPE_BYTES, REMOVAL_KIND,
    is_document_kind, is_removal_kind,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_for_bytes_verify_content_and_blob_hash_identity(
        media_type in "[a-z]{1,16}/[a-z0-9.+-]{1,24}",
        bytes in prop::collection::vec(any::<u8>(), 0..256),
        flip_idx in any::<prop::sample::Index>(),
    ) {
        let doc = DocumentRef::for_bytes(&media_type, &bytes).unwrap();
        prop_assert_eq!(&doc.media_type, &media_type);
        prop_assert_eq!(doc.size, u64::try_from(bytes.len()).unwrap());
        prop_assert!(doc.check().is_ok());
        prop_assert!(doc.verify_content(&bytes).is_ok());
        let blob_hash = doc.blob_hash();
        prop_assert_eq!(blob_hash.as_bytes(), doc.content.as_bytes());

        // Appending a byte must trigger DocumentError::Size.
        let mut extended = bytes.clone();
        extended.push(0xAA);
        prop_assert_eq!(
            doc.verify_content(&extended),
            Err(DocumentError::Size {
                named: doc.size,
                actual: doc.size + 1,
            })
        );

        // Flipping one bit at the same length must trigger DocumentError::Hash.
        if !bytes.is_empty() {
            let mut mutated = bytes;
            let idx = flip_idx.index(mutated.len());
            mutated[idx] ^= 0x01;
            prop_assert_eq!(doc.verify_content(&mutated), Err(DocumentError::Hash));
        }
    }

    #[test]
    fn prop_media_type_boundaries_and_nfc_enforcement(
        valid_len in 1usize..=MAX_MEDIA_TYPE_BYTES,
        over_delta in 1usize..64,
        bytes in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        let ok_mt = "a".repeat(valid_len);
        prop_assert!(DocumentRef::for_bytes(&ok_mt, &bytes).is_ok());

        // Empty media type rejected.
        prop_assert!(matches!(
            DocumentRef::for_bytes("", &bytes),
            Err(DocumentError::MediaType(_))
        ));

        // Oversized media type rejected.
        let too_long = "a".repeat(MAX_MEDIA_TYPE_BYTES + over_delta);
        prop_assert!(matches!(
            DocumentRef::for_bytes(&too_long, &bytes),
            Err(DocumentError::MediaType(_))
        ));

        // Non-NFC (NFD e + combining acute) rejected.
        let matched = matches!(
            DocumentRef::for_bytes("text/e\u{0301}", &bytes),
            Err(DocumentError::MediaType(_))
        );
        prop_assert!(matched);
    }

    #[test]
    fn prop_serde_roundtrip_and_unknown_field_rejection(
        media_type in "[a-z]{1,12}/[a-z]{1,12}",
        bytes in prop::collection::vec(any::<u8>(), 0..64),
        extra_field in "[a-z][a-z0-9_]{1,10}",
    ) {
        let doc = DocumentRef::for_bytes(&media_type, &bytes).unwrap();
        let json = serde_json::to_vec(&doc).unwrap();
        let decoded: DocumentRef = serde_json::from_slice(&json).unwrap();
        prop_assert_eq!(&decoded, &doc);

        prop_assume!(
            extra_field != "media_type" && extra_field != "content" && extra_field != "size"
        );
        let mut val: serde_json::Value = serde_json::from_slice(&json).unwrap();
        val.as_object_mut()
            .unwrap()
            .insert(extra_field, serde_json::Value::Bool(true));
        prop_assert!(serde_json::from_value::<DocumentRef>(val).is_err());
    }

    #[test]
    fn prop_kind_predicates_are_exact(
        other in "[a-z.]{0,24}",
    ) {
        prop_assert!(is_document_kind(DOCUMENT_KIND));
        prop_assert!(!is_removal_kind(DOCUMENT_KIND));
        prop_assert!(is_removal_kind(REMOVAL_KIND));
        prop_assert!(!is_document_kind(REMOVAL_KIND));

        if other != DOCUMENT_KIND {
            prop_assert!(!is_document_kind(&other));
        }
        if other != REMOVAL_KIND {
            prop_assert!(!is_removal_kind(&other));
        }
    }
}
