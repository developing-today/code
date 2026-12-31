//! Pass 5 property-based audit suite for `id_store::documents` (run `044607`).
//!
//! Run telemetry:
//! - Active runtime model: Gemini (executing runtime only exposes the generic name `Gemini`)
//! - UTC timestamp: 2026-12-31T04:46:07Z
//! - Local timestamp: 2026-12-30T22:46:07-06:00 (America/Chicago)
//! - Selection seed: `Gemini|2026-12-31T04:46:07Z|2026-12-30T22:46:07-06:00`
//! - Refs: #4405

use id_store::documents::{
    DOCUMENT_KIND, DocumentError, DocumentRef, MAX_MEDIA_TYPE_BYTES, REMOVAL_KIND,
    is_document_kind, is_removal_kind,
};
use proptest::prelude::*;

fn err_case(err: impl std::fmt::Debug) -> TestCaseError {
    TestCaseError::fail(format!("unexpected error: {err:?}"))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_document_ref_for_bytes_verify_content_and_blob_hash_fidelity(
        media_type in "[a-z]{1,12}/[a-z0-9.+-]{1,20}",
        payload in prop::collection::vec(any::<u8>(), 0..=256),
        other_kind in "[a-z]{1,10}\\.[a-z]{1,10}",
    ) {
        prop_assert!(is_document_kind(DOCUMENT_KIND));
        prop_assert!(is_removal_kind(REMOVAL_KIND));
        prop_assert!(!is_document_kind(REMOVAL_KIND));
        prop_assert!(!is_removal_kind(DOCUMENT_KIND));
        if other_kind != DOCUMENT_KIND {
            prop_assert!(!is_document_kind(&other_kind));
        }
        if other_kind != REMOVAL_KIND {
            prop_assert!(!is_removal_kind(&other_kind));
        }

        let doc = DocumentRef::for_bytes(&media_type, &payload).map_err(err_case)?;
        prop_assert_eq!(&doc.media_type, &media_type);
        prop_assert_eq!(doc.size, u64::try_from(payload.len()).map_err(err_case)?);
        doc.check().map_err(err_case)?;
        doc.verify_content(&payload).map_err(err_case)?;

        // Blob hash bytes must mirror p2panda BLAKE3 hash bytes identically.
        let blob_hash = doc.blob_hash();
        prop_assert_eq!(blob_hash.as_bytes(), doc.content.as_bytes());
    }

    #[test]
    fn prop_verify_content_checks_size_before_hash_and_detects_single_bit_flip(
        payload in prop::collection::vec(any::<u8>(), 1..=128),
        flip_idx in 0usize..=128,
        flip_mask in 1u8..=255,
        extra_byte in any::<u8>(),
    ) {
        let doc = DocumentRef::for_bytes("application/octet-stream", &payload).map_err(err_case)?;

        // Length mismatch returns DocumentError::Size with exact named and actual counts.
        let mut longer = payload.clone();
        longer.push(extra_byte);
        prop_assert_eq!(
            doc.verify_content(&longer),
            Err(DocumentError::Size {
                named: u64::try_from(payload.len()).map_err(err_case)?,
                actual: u64::try_from(longer.len()).map_err(err_case)?,
            })
        );

        // Same-length payload with any bit flipped returns DocumentError::Hash.
        let mut mutated = payload;
        let idx = flip_idx % mutated.len();
        mutated[idx] ^= flip_mask;
        prop_assert_eq!(doc.verify_content(&mutated), Err(DocumentError::Hash));
    }

    #[test]
    fn prop_media_type_length_and_nfc_boundaries(
        extra in 1usize..=32,
        payload in prop::collection::vec(any::<u8>(), 0..=16),
    ) {
        // Empty media type fails.
        prop_assert!(matches!(
            DocumentRef::for_bytes("", &payload),
            Err(DocumentError::MediaType(_))
        ));

        // 1-byte and exact MAX_MEDIA_TYPE_BYTES pass.
        DocumentRef::for_bytes("x", &payload).map_err(err_case)?;
        let exact = "a".repeat(MAX_MEDIA_TYPE_BYTES);
        DocumentRef::for_bytes(&exact, &payload).map_err(err_case)?;

        // Overlong media type fails.
        let overlong = "a".repeat(MAX_MEDIA_TYPE_BYTES + extra);
        prop_assert!(matches!(
            DocumentRef::for_bytes(&overlong, &payload),
            Err(DocumentError::MediaType(_))
        ));

        // Decomposed NFD fails; composed NFC passes.
        let nfd_rejected = matches!(
            DocumentRef::for_bytes("text/cafe\u{0301}", &payload),
            Err(DocumentError::MediaType(_))
        );
        prop_assert!(nfd_rejected);
        DocumentRef::for_bytes("text/caf\u{00e9}", &payload).map_err(err_case)?;
    }

    #[test]
    fn prop_document_ref_json_roundtrip_and_deny_unknown_fields(
        media_type in "[a-z]{1,10}/[a-z]{1,10}",
        payload in prop::collection::vec(any::<u8>(), 0..=64),
        extra_key in "[a-z]{3,10}",
    ) {
        prop_assume!(extra_key != "media_type" && extra_key != "content" && extra_key != "size");
        let doc = DocumentRef::for_bytes(&media_type, &payload).map_err(err_case)?;
        let json = serde_json::to_value(&doc).map_err(err_case)?;
        let roundtripped: DocumentRef = serde_json::from_value(json.clone()).map_err(err_case)?;
        prop_assert_eq!(roundtripped, doc);

        // Injecting an unknown field must fail deserialization (`deny_unknown_fields`).
        let mut obj = json
            .as_object()
            .cloned()
            .ok_or_else(|| TestCaseError::fail("expected JSON object"))?;
        obj.insert(extra_key, serde_json::Value::Bool(true));
        let bad: Result<DocumentRef, _> = serde_json::from_value(serde_json::Value::Object(obj));
        prop_assert!(bad.is_err());
    }
}
