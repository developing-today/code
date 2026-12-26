//! Property-based tests for `id_store::documents` content-hash verification,
//! media-type NFC/length bounds, wire-schema strictness, and kind predicates
//! (Refs #182, #195, #4405, #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_store::documents::{
    DOCUMENT_KIND, DocumentError, DocumentRef, MAX_MEDIA_TYPE_BYTES, REMOVAL_KIND,
    is_document_kind, is_removal_kind,
};
use proptest::prelude::*;

fn arb_media_type() -> impl Strategy<Value = String> {
    ("[a-z]{1,16}", "[a-z0-9.+-]{1,32}")
        .prop_map(|(top, sub)| format!("{top}/{sub}"))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn for_bytes_verify_content_and_blob_hash_agree_for_all_payloads(
        media_type in arb_media_type(),
        bytes in prop::collection::vec(any::<u8>(), 0..512),
        flip_idx in any::<usize>(),
    ) {
        let doc = DocumentRef::for_bytes(&media_type, &bytes).expect("valid document ref");
        prop_assert_eq!(doc.media_type.as_str(), media_type.as_str());
        prop_assert_eq!(doc.size, u64::try_from(bytes.len()).unwrap());
        prop_assert!(doc.check().is_ok());
        prop_assert!(doc.verify_content(&bytes).is_ok());
        prop_assert_eq!(doc.blob_hash(), iroh_blobs::Hash::new(&bytes));

        // Any extra byte triggers Size error before hash comparison.
        let mut longer = bytes.clone();
        longer.push(0xAA);
        prop_assert!(matches!(
            doc.verify_content(&longer),
            Err(DocumentError::Size { named, actual })
                if named == doc.size && actual == doc.size + 1
        ), "expected Size error for the longer content");

        // Flipping any bit in a non-empty payload triggers Hash error.
        if !bytes.is_empty() {
            let mut mutated = bytes;
            let idx = flip_idx % mutated.len();
            mutated[idx] ^= 0x01;
            prop_assert_eq!(doc.verify_content(&mutated), Err(DocumentError::Hash));
        }
    }

    #[test]
    fn media_type_bounds_and_nfc_normalization_enforced(
        extra in 1usize..=64,
        prefix in "[a-z]{1,12}",
    ) {
        prop_assert!(matches!(
            DocumentRef::for_bytes("", b"body"),
            Err(DocumentError::MediaType(_))
        ));

        let exact_max = "a".repeat(MAX_MEDIA_TYPE_BYTES);
        prop_assert!(DocumentRef::for_bytes(&exact_max, b"body").is_ok());

        let over_max = "a".repeat(MAX_MEDIA_TYPE_BYTES + extra);
        prop_assert!(matches!(
            DocumentRef::for_bytes(&over_max, b"body"),
            Err(DocumentError::MediaType(_))
        ));

        // Combining acute accent after 'e' is NFD, not NFC.
        let nfd = format!("{prefix}/e\u{0301}");
        prop_assert!(matches!(
            DocumentRef::for_bytes(&nfd, b"body"),
            Err(DocumentError::MediaType(_))
        ));
    }

    #[test]
    fn json_and_postcard_round_trips_and_deny_unknown_fields(
        media_type in arb_media_type(),
        bytes in prop::collection::vec(any::<u8>(), 0..256),
    ) {
        let doc = DocumentRef::for_bytes(&media_type, &bytes).expect("valid doc");

        let json_str = serde_json::to_string(&doc).expect("json serialize");
        let from_json: DocumentRef = serde_json::from_str(&json_str).expect("json deserialize");
        prop_assert_eq!(&from_json, &doc);

        // Unknown fields must be rejected by #[serde(deny_unknown_fields)].
        let mut obj: serde_json::Value = serde_json::from_str(&json_str).expect("json value");
        obj.as_object_mut()
            .unwrap()
            .insert("unexpected_extra".to_owned(), serde_json::Value::Bool(true));
        prop_assert!(serde_json::from_value::<DocumentRef>(obj).is_err());

        let pc = postcard::to_allocvec(&doc).expect("postcard encode");
        let from_pc: DocumentRef = postcard::from_bytes(&pc).expect("postcard decode");
        prop_assert_eq!(&from_pc, &doc);
    }

    #[test]
    fn document_and_removal_kind_predicates_are_exact_and_disjoint(kind in ".*") {
        let is_doc = is_document_kind(&kind);
        let is_rem = is_removal_kind(&kind);
        prop_assert_eq!(is_doc, kind == DOCUMENT_KIND);
        prop_assert_eq!(is_rem, kind == REMOVAL_KIND);
        prop_assert!(!(is_doc && is_rem));
    }
}
