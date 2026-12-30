//! Property-based tests for `id_store::documents` (Pass 4 audit, run 154217).
//!
//! Refs #182, Refs #195.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_store::documents::{
    DOCUMENT_KIND, DocumentError, DocumentRecord, DocumentRef, MAX_MEDIA_TYPE_BYTES, REMOVAL_KIND,
    is_document_kind, is_removal_kind,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn arb_valid_media_type() -> impl Strategy<Value = String> {
    "[a-z]{1,16}/[a-z0-9.+-]{1,32}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_document_kind_predicates_disjoint(kind in ".{0,32}") {
        prop_assert!(is_document_kind(DOCUMENT_KIND));
        prop_assert!(is_removal_kind(REMOVAL_KIND));
        prop_assert!(!(is_document_kind(&kind) && is_removal_kind(&kind)));
        prop_assert_eq!(is_document_kind(&kind), kind == DOCUMENT_KIND);
        prop_assert_eq!(is_removal_kind(&kind), kind == REMOVAL_KIND);
    }

    #[test]
    fn prop_document_ref_for_bytes_and_verify_roundtrip(
        media_type in arb_valid_media_type(),
        bytes in prop::collection::vec(any::<u8>(), 0..512),
    ) {
        let doc = DocumentRef::for_bytes(&media_type, &bytes).unwrap();
        prop_assert_eq!(doc.media_type.as_str(), media_type.as_str());
        prop_assert_eq!(doc.size, bytes.len() as u64);
        prop_assert_eq!(doc.content, Hash::digest(&bytes));
        // blob_hash() returns an owned iroh_blobs::Hash (src/documents.rs:146);
        // bind it so as_bytes() does not borrow a temporary.
        let blob_hash = doc.blob_hash();
        prop_assert_eq!(blob_hash.as_bytes(), doc.content.as_bytes());
        prop_assert!(doc.check().is_ok());
        prop_assert!(doc.verify_content(&bytes).is_ok());
    }

    #[test]
    fn prop_document_ref_rejects_wrong_size_and_corrupted_bytes(
        media_type in arb_valid_media_type(),
        bytes in prop::collection::vec(any::<u8>(), 1..256),
        flip_idx in any::<prop::sample::Index>(),
        extra_byte in any::<u8>(),
    ) {
        let doc = DocumentRef::for_bytes(&media_type, &bytes).unwrap();

        // Wrong size returns DocumentError::Size before hash comparison
        let mut extended = bytes.clone();
        extended.push(extra_byte);
        prop_assert_eq!(
            doc.verify_content(&extended),
            Err(DocumentError::Size {
                named: bytes.len() as u64,
                actual: extended.len() as u64,
            })
        );

        // Same size, single bit flip returns DocumentError::Hash
        let mut corrupted = bytes;
        let idx = flip_idx.index(corrupted.len());
        corrupted[idx] ^= 0x01;
        prop_assert_eq!(doc.verify_content(&corrupted), Err(DocumentError::Hash));
    }

    #[test]
    fn prop_document_ref_media_type_bounds_and_nfc(
        suffix_len in 1usize..64,
        bytes in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        // Empty media type rejected
        prop_assert!(matches!(
            DocumentRef::for_bytes("", &bytes),
            Err(DocumentError::MediaType(_))
        ));

        // Exact MAX_MEDIA_TYPE_BYTES accepted
        let exact = "a".repeat(MAX_MEDIA_TYPE_BYTES);
        prop_assert!(DocumentRef::for_bytes(&exact, &bytes).is_ok());

        // Exceeding MAX_MEDIA_TYPE_BYTES rejected
        let overlong = "a".repeat(MAX_MEDIA_TYPE_BYTES + suffix_len);
        prop_assert!(matches!(
            DocumentRef::for_bytes(&overlong, &bytes),
            Err(DocumentError::MediaType(_))
        ));

        // Non-NFC (NFD decomposed e + combining acute accent) rejected
        let nfd = "text/cafe\u{0301}";
        prop_assert!(matches!(
            DocumentRef::for_bytes(nfd, &bytes),
            Err(DocumentError::MediaType(_))
        ));
    }

    #[test]
    fn prop_document_ref_serde_roundtrip_and_deny_unknown_fields(
        media_type in arb_valid_media_type(),
        bytes in prop::collection::vec(any::<u8>(), 0..128),
        author in any::<[u8; 32]>(),
        removal_bytes in proptest::option::of(any::<[u8; 32]>()),
    ) {
        let doc = DocumentRef::for_bytes(&media_type, &bytes).unwrap();
        let encoded = serde_json::to_string(&doc).unwrap();
        let decoded: DocumentRef = serde_json::from_str(&encoded).unwrap();
        prop_assert_eq!(&decoded, &doc);

        // Unknown field must be rejected by #[serde(deny_unknown_fields)]
        let mut obj: serde_json::Value = serde_json::from_str(&encoded).unwrap();
        obj.as_object_mut()
            .unwrap()
            .insert("unexpected".to_owned(), serde_json::Value::Bool(true));
        let with_unknown = serde_json::to_string(&obj).unwrap();
        prop_assert!(serde_json::from_str::<DocumentRef>(&with_unknown).is_err());

        // DocumentRecord preserves DocumentRef even when removal is present
        let rec = DocumentRecord {
            id: Hash::digest(&author),
            author,
            document: doc.clone(),
            removal: removal_bytes.map(Hash::from_bytes),
        };
        prop_assert_eq!(rec.document, doc);
    }
}
