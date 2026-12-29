//! Property-based tests for `id_sync::artifact`.
//!
//! Covers `record_profile` classification, `is_friend_request_id` validation,
//! `SignedArtifact` sign/verify/parsed round-trips, tampering rejection, and
//! `ArtifactLog` insert/dedup/head_seq/paging invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::artifact::{
    ArtifactLog, DOCUMENT, Document, Kind, ProfileError, RecordProfile, SignedArtifact, Stored,
    TAG, Tag, is_friend_request_id, record_profile,
};
use proptest::prelude::*;

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

proptest! {
    #[test]
    fn prop_record_profile_classifies_json_cbor_and_rejects_empty_or_other(
        tail in prop::collection::vec(any::<u8>(), 0..32),
        cbor_prefix in 0xa0u8..=0xbb,
    ) {
        prop_assert_eq!(record_profile(&[]), Err(ProfileError::Empty));

        let mut json_bytes = vec![b'{'];
        json_bytes.extend_from_slice(&tail);
        prop_assert_eq!(record_profile(&json_bytes), Ok(RecordProfile::LegacyArtifactJson));

        let mut cbor_bytes = vec![cbor_prefix];
        cbor_bytes.extend_from_slice(&tail);
        prop_assert_eq!(record_profile(&cbor_bytes), Ok(RecordProfile::SignedEnvelopeCbor));

        // 0x00 is neither JSON object ('{') nor CBOR map (0xa0..=0xbb).
        let mut unknown = vec![0x00u8];
        unknown.extend_from_slice(&tail);
        prop_assert_eq!(record_profile(&unknown), Err(ProfileError::Unrecognized(0x00)));
    }

    #[test]
    fn prop_is_friend_request_id_accepts_32_hex_and_rejects_short_or_non_hex(
        raw in any::<[u8; 16]>(),
        bad in "[^a-f0-9]{1,32}|[a-f0-9]{1,31}|[a-f0-9]{33,64}",
    ) {
        let mut valid_hex = String::with_capacity(64);
        for b in raw {
            use std::fmt::Write as _;
            let _ = write!(valid_hex, "{b:02x}");
        }
        prop_assert!(is_friend_request_id(&valid_hex));
        prop_assert!(!is_friend_request_id(&bad));
    }

    #[test]
    fn prop_signed_artifact_document_and_tag_roundtrip_and_tamper_rejection(
        seed in 1u8..=250,
        text in "[a-zA-Z0-9 _-]{1,48}",
        tag_name in "[a-z0-9_-]{1,16}",
        tag_value in prop::option::of("[a-zA-Z0-9 _-]{1,24}"),
    ) {
        let sk = key(seed);

        let doc_kind = Kind::Document(Document {
            media_type: "application/json".to_owned(),
            content: serde_json::json!({ "text": text }),
        });
        let (doc_wire, doc_body) = doc_kind.encode().unwrap();
        prop_assert_eq!(doc_wire, DOCUMENT);

        let first = SignedArtifact::sign(&sk, 1, "", doc_wire, doc_body).unwrap();
        prop_assert_eq!(first.verify().ok(), Some(()));
        prop_assert_eq!(first.parsed().unwrap(), Some(doc_kind));

        // Tampering with body must fail verification.
        let mut tampered = first.clone();
        tampered.body = serde_json::json!({ "text": "tampered!" });
        prop_assert!(tampered.verify().is_err());

        // Chained second artifact (Tag) referencing first.hash as prev and subject.
        let tag_kind = Kind::Tag(Tag {
            subject: first.hash.clone(),
            name: tag_name,
            value: tag_value,
        });
        let (tag_wire, tag_body) = tag_kind.encode().unwrap();
        prop_assert_eq!(tag_wire, TAG);

        let second = SignedArtifact::sign(&sk, 2, &first.hash, tag_wire, tag_body).unwrap();
        prop_assert_eq!(second.verify().ok(), Some(()));
        prop_assert_eq!(second.parsed().unwrap(), Some(tag_kind));

        // ArtifactLog insert, duplicate idempotency, head_seq, and paging.
        let mut log = ArtifactLog::default();
        prop_assert_eq!(log.head_seq(&first.author), 0);
        prop_assert_eq!(log.insert(first.clone()).unwrap(), Stored::New);
        prop_assert_eq!(log.insert(first.clone()).unwrap(), Stored::Duplicate);
        prop_assert_eq!(log.head_seq(&first.author), 1);

        prop_assert_eq!(log.insert(second.clone()).unwrap(), Stored::New);
        prop_assert_eq!(log.head_seq(&first.author), 2);
        prop_assert_eq!(log.page(&first.author, 0), vec![first.clone(), second.clone()]);
        prop_assert_eq!(log.page(&first.author, 1), vec![second]);
        prop_assert!(log.page(&first.author, 2).is_empty());
    }

    #[test]
    fn prop_sign_rejects_zero_seq(seed in 1u8..=250) {
        let sk = key(seed);
        let res = SignedArtifact::sign(
            &sk,
            0,
            "",
            "custom_unknown",
            serde_json::json!({ "ok": true }),
        );
        prop_assert!(res.is_err());
    }
}
