#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Cross-module property-based tests for `artifact`, `transfer`, `graph_frontier`, and `log_sync`.

use ed25519_dalek::SigningKey;
use id_sync::artifact::{
    DOCUMENT, Document, Kind, MAX_AFTER, RecordProfile, SignedArtifact, TAG, Tag,
    is_friend_request_id, record_profile,
};
use id_sync::log_sync::{SESSION_DEADLINE, SYNC_ALPN, SYNC_ALPN_V2, Tally};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn signed_artifact_document_and_tag_roundtrip_verify_and_tamper_rejection(
        key_seed in any::<[u8; 32]>(),
        seq in 1u64..1000u64,
        title in "[A-Za-z0-9 _-]{1,40}",
        tag_name in "[a-z0-9_-]{1,24}",
        tag_val in "[a-z0-9 _-]{1,24}",
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let doc_kind = Kind::Document(Document {
            media_type: "application/json".to_owned(),
            content: serde_json::json!({ "title": title }),
        });
        let (kind_str, body) = doc_kind.encode().unwrap();
        prop_assert_eq!(kind_str, DOCUMENT);

        let art1 = SignedArtifact::sign(&key, seq, "", kind_str, body).unwrap();
        art1.verify().unwrap();
        prop_assert_eq!(art1.parsed().unwrap(), Some(doc_kind));

        // Chaining a Tag artifact on art1.hash preserves verification and parsed Kind.
        let tag_kind = Kind::Tag(Tag {
            subject: art1.hash.clone(),
            name: tag_name,
            value: Some(tag_val),
        });
        let (tag_str, tag_body) = tag_kind.encode().unwrap();
        prop_assert_eq!(tag_str, TAG);

        let art2 = SignedArtifact::sign(&key, seq + 1, &art1.hash, tag_str, tag_body).unwrap();
        art2.verify().unwrap();
        prop_assert_eq!(art2.parsed().unwrap(), Some(tag_kind));

        // JSON round-trip preserves exact struct equality and verification.
        let wire = serde_json::to_vec(&art2).unwrap();
        prop_assert_eq!(record_profile(&wire).unwrap(), RecordProfile::LegacyArtifactJson);
        let decoded: SignedArtifact = serde_json::from_slice(&wire).unwrap();
        decoded.verify().unwrap();
        prop_assert_eq!(decoded.clone(), art2);

        // Tampering with seq invalidates verification.
        let mut tampered = decoded;
        tampered.seq = tampered.seq.wrapping_add(1);
        prop_assert!(tampered.verify().is_err());
    }

    #[test]
    fn artifact_record_profile_detection_and_friend_request_id_hygiene(
        hex_bytes in prop::collection::vec(any::<u8>(), 16..=16),
        bad_text in "[^0-9a-f]{1,16}",
    ) {
        let mut hex_id = String::with_capacity(32);
        for b in &hex_bytes {
            use std::fmt::Write as _;
            let _ = write!(&mut hex_id, "{b:02x}");
        }
        prop_assert!(is_friend_request_id(&hex_id));
        prop_assert!(!is_friend_request_id(&bad_text));

        // Empty slice fails profile detection cleanly.
        prop_assert!(record_profile(&[]).is_err());
        prop_assert_eq!(record_profile(b"{\"a\":1}").unwrap(), RecordProfile::LegacyArtifactJson);
    }

    #[test]
    fn artifact_chain_after_frontier_bounds_and_log_sync_constants(
        key_seed in any::<[u8; 32]>(),
        extra in 1usize..10usize,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        // Zero sequence is always rejected.
        prop_assert!(SignedArtifact::sign(&key, 0, "", "custom.note", serde_json::json!({})).is_err(), "condition must hold");

        // Exceeding MAX_AFTER frontier entries is rejected fail-closed.
        let too_many_after: Vec<String> = (0..(MAX_AFTER + extra))
            .map(|i| format!("{i:064x}"))
            .collect();
        prop_assert!(
            SignedArtifact::sign_after(&key, 1, "", "custom.note", serde_json::json!({}), too_many_after).is_err()
        , "condition must hold");

        // Log sync protocol constants and default Tally invariants.
        prop_assert_ne!(SYNC_ALPN, SYNC_ALPN_V2);
        prop_assert!(SESSION_DEADLINE.as_secs() > 0);
        let tally = Tally::default();
        prop_assert_eq!(tally.accepted, 0);
        prop_assert_eq!(tally.duplicates, 0);
        prop_assert_eq!(tally.held, 0);
        prop_assert_eq!(tally.refused, 0);
        prop_assert_eq!(tally.forks, 0);
        prop_assert_eq!(tally.voided, 0);
    }
}
