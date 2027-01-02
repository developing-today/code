//! Pass 7 property-based integration tests for `id_store::documents`
//! (`DocumentRef::for_bytes`, `check`, `verify_content`, `blob_hash`,
//! `is_document_kind`, `is_removal_kind`, and strict `serde_json` round-trips).

use id_store::documents::{
    DOCUMENT_KIND, DocumentError, DocumentRef, MAX_MEDIA_TYPE_BYTES, REMOVAL_KIND,
    is_document_kind, is_removal_kind,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `is_document_kind` and `is_removal_kind` match only their exact constants
    /// and are mutually disjoint.
    #[test]
    fn prop_kind_predicates_exact_and_disjoint(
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

    /// Any valid ASCII/NFC media type of length `1..=MAX_MEDIA_TYPE_BYTES`
    /// constructs a `DocumentRef` that verifies its bytes, matches `blob_hash`,
    /// round-trips through JSON, and rejects unknown JSON fields.
    #[test]
    fn prop_for_bytes_verify_content_and_json_roundtrip(
        media_type in "[a-z0-9/+.\\-]{1,128}",
        bytes in proptest::collection::vec(any::<u8>(), 0..=512),
    ) {
        let doc = DocumentRef::for_bytes(&media_type, &bytes)
            .map_err(|e| TestCaseError::fail(format!("for_bytes failed: {e}")))?;
        prop_assert_eq!(doc.media_type.as_str(), media_type.as_str());
        prop_assert_eq!(doc.size, u64::try_from(bytes.len()).unwrap_or(u64::MAX));
        prop_assert_eq!(doc.check(), Ok(()));
        prop_assert_eq!(doc.verify_content(&bytes), Ok(()));
        let blob_hash = doc.blob_hash();
        prop_assert_eq!(blob_hash.as_bytes(), doc.content.as_bytes());

        let encoded = serde_json::to_string(&doc)
            .map_err(|e| TestCaseError::fail(format!("to_string: {e}")))?;
        let decoded: DocumentRef = serde_json::from_str(&encoded)
            .map_err(|e| TestCaseError::fail(format!("from_str: {e}")))?;
        prop_assert_eq!(decoded, doc);

        let mut val: serde_json::Value = serde_json::from_str(&encoded)
            .map_err(|e| TestCaseError::fail(format!("parse value: {e}")))?;
        if let Some(obj) = val.as_object_mut() {
            obj.insert("extra_field".to_owned(), serde_json::json!(123));
        }
        let tampered = serde_json::to_string(&val)
            .map_err(|e| TestCaseError::fail(format!("serialize tampered: {e}")))?;
        prop_assert!(serde_json::from_str::<DocumentRef>(&tampered).is_err());
    }

    /// `for_bytes` rejects empty media types, media types exceeding
    /// `MAX_MEDIA_TYPE_BYTES`, and non-NFC Unicode strings (`e` + combining acute).
    #[test]
    fn prop_media_type_bounds_and_nfc_enforced(
        extra in 1usize..=64usize,
        prefix in "[a-z]{0,16}",
        bytes in proptest::collection::vec(any::<u8>(), 0..=64),
    ) {
        prop_assert!(matches!(
            DocumentRef::for_bytes("", &bytes),
            Err(DocumentError::MediaType(_))
        ));

        let too_long = "a".repeat(MAX_MEDIA_TYPE_BYTES + extra);
        prop_assert!(matches!(
            DocumentRef::for_bytes(&too_long, &bytes),
            Err(DocumentError::MediaType(_))
        ));

        // NFD decomposed 'e' + U+0301 is not NFC.
        let non_nfc = format!("{prefix}e\u{0301}");
        prop_assert!(matches!(
            DocumentRef::for_bytes(&non_nfc, &bytes),
            Err(DocumentError::MediaType(_))
        ));
    }

    /// `verify_content` checks length first (`DocumentError::Size`) and then
    /// content hash (`DocumentError::Hash`) on same-length tampered bytes.
    #[test]
    fn prop_verify_content_size_precedes_hash_and_detects_bitflip(
        bytes in proptest::collection::vec(any::<u8>(), 1..=256),
        flip_pos in any::<usize>(),
        extra_byte in any::<u8>(),
    ) {
        let doc = DocumentRef::for_bytes("application/octet-stream", &bytes)
            .map_err(|e| TestCaseError::fail(format!("for_bytes: {e}")))?;

        let mut extended = bytes.clone();
        extended.push(extra_byte);
        prop_assert_eq!(
            doc.verify_content(&extended),
            Err(DocumentError::Size {
                named: doc.size,
                actual: doc.size + 1,
            })
        );

        let mut flipped = bytes;
        let idx = flip_pos % flipped.len();
        flipped[idx] ^= 0x01;
        prop_assert_eq!(doc.verify_content(&flipped), Err(DocumentError::Hash));
    }
}
