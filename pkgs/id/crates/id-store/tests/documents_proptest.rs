//! Property-based tests for `id_store::documents` (#182, #195, #4405).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::documents::{
    DOCUMENT_KIND, DocumentError, DocumentRef, MAX_MEDIA_TYPE_BYTES, REMOVAL_KIND,
    is_document_kind, is_removal_kind,
};
use proptest::prelude::*;

fn valid_media_type() -> impl Strategy<Value = String> {
    "[a-z0-9/+.\\-]{1,128}"
}

proptest! {
    #[test]
    fn for_bytes_and_verify_content_roundtrip(
        media_type in valid_media_type(),
        bytes in prop::collection::vec(any::<u8>(), 0..=2048),
    ) {
        let doc = DocumentRef::for_bytes(&media_type, &bytes).unwrap();
        prop_assert_eq!(&doc.media_type, &media_type);
        prop_assert_eq!(doc.size, u64::try_from(bytes.len()).unwrap());
        prop_assert!(doc.check().is_ok());
        prop_assert!(doc.verify_content(&bytes).is_ok());
        prop_assert_eq!(doc.blob_hash(), iroh_blobs::Hash::new(&bytes));
    }

    #[test]
    fn single_byte_tamper_rejected_with_hash_error(
        media_type in valid_media_type(),
        bytes in prop::collection::vec(any::<u8>(), 1..=1024),
        pos in any::<usize>(),
        delta in 1u8..=255u8,
    ) {
        let doc = DocumentRef::for_bytes(&media_type, &bytes).unwrap();
        let mut tampered = bytes;
        let idx = pos % tampered.len();
        tampered[idx] = tampered[idx].wrapping_add(delta);
        prop_assert_eq!(doc.verify_content(&tampered), Err(DocumentError::Hash));
    }

    #[test]
    fn size_mismatch_rejected_before_hash(
        media_type in valid_media_type(),
        bytes in prop::collection::vec(any::<u8>(), 0..=1024),
        extra_byte in any::<u8>(),
        wrong_delta in 1u64..=4096u64,
    ) {
        let doc = DocumentRef::for_bytes(&media_type, &bytes).unwrap();

        let mut extended = bytes.clone();
        extended.push(extra_byte);
        prop_assert_eq!(
            doc.verify_content(&extended),
            Err(DocumentError::Size {
                named: doc.size,
                actual: u64::try_from(extended.len()).unwrap(),
            })
        );

        let mut wrong_size_doc = doc;
        wrong_size_doc.size = wrong_size_doc.size.wrapping_add(wrong_delta);
        prop_assert_eq!(
            wrong_size_doc.verify_content(&bytes),
            Err(DocumentError::Size {
                named: wrong_size_doc.size,
                actual: u64::try_from(bytes.len()).unwrap(),
            })
        );
    }

    #[test]
    fn media_type_length_over_max_rejected(
        extra in 1usize..=128usize,
        bytes in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let too_long = "a".repeat(MAX_MEDIA_TYPE_BYTES + extra);
        let err = DocumentRef::for_bytes(&too_long, &bytes).unwrap_err();
        prop_assert!(matches!(err, DocumentError::MediaType(_)));
    }

    #[test]
    fn serde_json_roundtrip_and_unknown_field_rejection(
        media_type in valid_media_type(),
        bytes in prop::collection::vec(any::<u8>(), 0..=512),
    ) {
        let doc = DocumentRef::for_bytes(&media_type, &bytes).unwrap();
        let json = serde_json::to_string(&doc).unwrap();
        let decoded: DocumentRef = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(&decoded, &doc);

        let mut value: serde_json::Value = serde_json::from_str(&json).unwrap();
        value
            .as_object_mut()
            .unwrap()
            .insert("unexpected_field".to_owned(), serde_json::json!(true));
        let rejected = serde_json::from_value::<DocumentRef>(value);
        prop_assert!(rejected.is_err());
    }

    #[test]
    fn kind_predicates_match_exact_constants(kind in "\\PC{0,32}") {
        prop_assert_eq!(is_document_kind(&kind), kind == DOCUMENT_KIND);
        prop_assert_eq!(is_removal_kind(&kind), kind == REMOVAL_KIND);
    }
}

#[test]
fn nfd_media_type_rejected_while_nfc_equivalent_accepted() {
    let nfd = "text/plain;x=e\u{0301}";
    let nfc = "text/plain;x=\u{00e9}";
    assert!(matches!(
        DocumentRef::for_bytes(nfd, b"body"),
        Err(DocumentError::MediaType(_))
    ));
    assert!(DocumentRef::for_bytes(nfc, b"body").is_ok());
    assert!(matches!(
        DocumentRef::for_bytes("", b"body"),
        Err(DocumentError::MediaType(_))
    ));
}
