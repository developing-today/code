//! Property-based audit suite for `id_store::documents` (run 003534).
//!
//! Audited module: `pkgs/id/crates/id-store/src/documents.rs`
//! Refs #182, #195, #4405, #20785

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_store::documents::{
    DOCUMENT_KIND, DocumentError, DocumentRef, MAX_MEDIA_TYPE_BYTES, REMOVAL_KIND,
    is_document_kind, is_removal_kind,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `DocumentRef::for_bytes` round-trips through `verify_content`, `blob_hash`,
    /// and `serde_json`, while rejecting any single-byte flip or length change.
    #[test]
    fn document_ref_verify_blob_hash_and_serde_roundtrip(
        media_type in "[a-z]{1,12}/[a-z0-9.+-]{1,16}",
        body in prop::collection::vec(any::<u8>(), 0..256),
        flip_idx in 0usize..256,
        flip_mask in 1u8..=255u8,
    ) {
        let doc = DocumentRef::for_bytes(&media_type, &body).expect("valid document ref");
        prop_assert_eq!(doc.size, u64::try_from(body.len()).expect("len fits u64"));
        prop_assert!(doc.check().is_ok());
        prop_assert!(doc.verify_content(&body).is_ok());
        prop_assert_eq!(doc.blob_hash(), iroh_blobs::Hash::new(&body));

        // Serde round-trip preserves exact equality and unknown-field rejection
        let json = serde_json::to_string(&doc).expect("serialize DocumentRef");
        let back: DocumentRef = serde_json::from_str(&json).expect("deserialize DocumentRef");
        prop_assert_eq!(&back, &doc);
        prop_assert!(back.verify_content(&body).is_ok());

        let mut val = serde_json::to_value(&doc).expect("to_value");
        val.as_object_mut()
            .expect("json object")
            .insert("extra".to_owned(), serde_json::json!(true));
        prop_assert!(serde_json::from_value::<DocumentRef>(val).is_err());

        // Length change fails with DocumentError::Size before hashing
        let mut longer = body.clone();
        longer.push(0xAA);
        prop_assert_eq!(
            doc.verify_content(&longer),
            Err(DocumentError::Size {
                named: doc.size,
                actual: doc.size + 1,
            })
        );

        // Single-byte mutation of non-empty body fails with DocumentError::Hash
        if !body.is_empty() {
            let mut mutated = body.clone();
            let pos = flip_idx % mutated.len();
            mutated[pos] ^= flip_mask;
            prop_assert_eq!(doc.verify_content(&mutated), Err(DocumentError::Hash));
        }
    }

    /// Media type validation enforces exact byte bounds `1..=MAX_MEDIA_TYPE_BYTES`
    /// and rejects NFD combining sequences.
    #[test]
    fn media_type_length_and_nfc_boundaries(
        len in 0usize..=(MAX_MEDIA_TYPE_BYTES + 16),
        prefix in "[a-z]{0,8}",
    ) {
        let candidate = "a".repeat(len);
        let res = DocumentRef::for_bytes(&candidate, b"payload");
        if (1..=MAX_MEDIA_TYPE_BYTES).contains(&len) {
            prop_assert!(res.is_ok());
        } else {
            prop_assert!(matches!(res, Err(DocumentError::MediaType(_))));
        }

        // NFD: 'e' + U+0301 combining acute accent must always be rejected
        let nfd = format!("{prefix}e\u{0301}");
        prop_assert!(matches!(
            DocumentRef::for_bytes(&nfd, b"payload"),
            Err(DocumentError::MediaType(_))
        ));

        // NFC: U+00E9 precomposed 'é' is valid when within byte ceiling
        let nfc = format!("{prefix}\u{00e9}");
        prop_assert!(DocumentRef::for_bytes(&nfc, b"payload").is_ok());
    }

    /// Event kind predicates match only their exact constants and are mutually exclusive.
    #[test]
    fn kind_predicates_are_exact_and_disjoint(kind in "[a-z0-9._-]{0,24}") {
        prop_assert_eq!(is_document_kind(&kind), kind == DOCUMENT_KIND);
        prop_assert_eq!(is_removal_kind(&kind), kind == REMOVAL_KIND);
        prop_assert!(!(is_document_kind(&kind) && is_removal_kind(&kind)));
        prop_assert!(is_document_kind(DOCUMENT_KIND));
        prop_assert!(is_removal_kind(REMOVAL_KIND));
    }
}
