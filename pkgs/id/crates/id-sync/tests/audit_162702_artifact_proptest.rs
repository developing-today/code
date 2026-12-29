//! Property-based tests for `id_sync::artifact` profile dispatch, signed
//! artifact invariants, frontier rules, and known/unknown kind parsing.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::artifact::{
    DOCUMENT, Document, FRIEND_REMOVE, FriendRemove, Kind, MAX_AFTER, MAX_DOCUMENT_BYTES,
    MAX_FRIEND_REMOVE_REQUESTS, ProfileError, RecordProfile, SignedArtifact, TAG, Tag,
    is_friend_request_id, record_profile, signed_bytes,
};
use proptest::prelude::*;

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn record_profile_partitions_first_byte_without_overlap(
        rest in prop::collection::vec(any::<u8>(), 0..32),
        first in any::<u8>(),
    ) {
        prop_assert_eq!(record_profile(&[]), Err(ProfileError::Empty));

        let mut buf = Vec::with_capacity(1 + rest.len());
        buf.push(first);
        buf.extend_from_slice(&rest);
        let got = record_profile(&buf);
        match first {
            b'{' => prop_assert_eq!(got, Ok(RecordProfile::LegacyArtifactJson)),
            0xa0..=0xbb => prop_assert_eq!(got, Ok(RecordProfile::SignedEnvelopeCbor)),
            other => prop_assert_eq!(got, Err(ProfileError::Unrecognized(other))),
        }
    }

    #[test]
    fn is_friend_request_id_accepts_only_32_lowercase_hex_chars(
        raw in any::<[u8; 16]>(),
        bad_extra in "[0-9a-f]{1,8}",
    ) {
        let valid = hex_lower(&raw);
        prop_assert!(is_friend_request_id(&valid));
        let upper = valid.to_ascii_uppercase();
        if upper != valid {
            prop_assert!(!is_friend_request_id(&upper));
        }
        prop_assert!(!is_friend_request_id(&valid[..31]));
        let too_long = format!("{valid}{bad_extra}");
        prop_assert!(!is_friend_request_id(&too_long));
    }

    #[test]
    fn document_and_tag_artifacts_sign_verify_parse_and_round_trip(
        key_bytes in any::<[u8; 32]>(),
        seq in 1_u64..100_000_u64,
        media_type in "[a-z]{1,16}/[a-z0-9.+-]{1,24}",
        payload_text in "[a-zA-Z0-9 _-]{0,128}",
        subject_bytes in any::<[u8; 32]>(),
        tag_name in "[a-z0-9_-]{1,32}",
        tag_value in proptest::option::of("[a-zA-Z0-9 _-]{0,64}"),
    ) {
        let key = SigningKey::from_bytes(&key_bytes);

        let doc = Kind::Document(Document {
            media_type: media_type.clone(),
            content: serde_json::json!({ "text": payload_text }),
        });
        let (doc_kind, doc_body) = doc.encode().unwrap();
        prop_assert_eq!(doc_kind, DOCUMENT);
        let signed_doc = SignedArtifact::sign(&key, seq, "", doc_kind, doc_body).unwrap();
        signed_doc.verify().unwrap();
        prop_assert_eq!(signed_doc.parsed().unwrap(), Some(doc.clone()));
        prop_assert_eq!(signed_doc.parsed_for_replay().unwrap(), Some(doc));

        let doc_json = serde_json::to_vec(&signed_doc).unwrap();
        prop_assert_eq!(record_profile(&doc_json), Ok(RecordProfile::LegacyArtifactJson));
        let round_tripped: SignedArtifact = serde_json::from_slice(&doc_json).unwrap();
        prop_assert_eq!(round_tripped.clone(), signed_doc);

        let tag = Kind::Tag(Tag {
            subject: hex_lower(&subject_bytes),
            name: tag_name,
            value: tag_value,
        });
        let (tag_kind, tag_body) = tag.encode().unwrap();
        prop_assert_eq!(tag_kind, TAG);
        let signed_tag = SignedArtifact::sign(&key, seq + 1, &round_tripped.hash, tag_kind, tag_body).unwrap();
        signed_tag.verify().unwrap();
        prop_assert_eq!(signed_tag.parsed().unwrap(), Some(tag));

        // Tampering with seq breaks verification.
        let mut tampered = signed_tag;
        tampered.seq = tampered.seq.wrapping_add(1);
        prop_assert!(tampered.verify().is_err());
    }

    #[test]
    fn friend_remove_and_unknown_kind_enforce_receipt_symmetry(
        key_a_bytes in any::<[u8; 32]>(),
        key_b_bytes in any::<[u8; 32]>(),
        seq in 1_u64..10_000_u64,
        req_raws in prop::collection::vec(any::<[u8; 16]>(), 0..=MAX_FRIEND_REMOVE_REQUESTS),
        unknown_kind in "custom_[a-z0-9]{1,12}",
    ) {
        let key_a = SigningKey::from_bytes(&key_a_bytes);
        let key_b = SigningKey::from_bytes(&key_b_bytes);
        let author_a = hex_lower(&key_a.verifying_key().to_bytes());
        let author_b = hex_lower(&key_b.verifying_key().to_bytes());

        // Deduplicate generated request IDs for the valid case.
        let mut reqs: Vec<String> = req_raws.iter().map(|r| hex_lower(r)).collect();
        reqs.sort();
        reqs.dedup();

        if author_a != author_b {
            let remove = Kind::FriendRemove(FriendRemove {
                a: author_a.clone(),
                b: author_b,
                requests: reqs.clone(),
            });
            let (kind, body) = remove.encode().unwrap();
            prop_assert_eq!(kind, FRIEND_REMOVE);
            let signed = SignedArtifact::sign(&key_a, seq, "", kind, body).unwrap();
            signed.verify().unwrap();
            prop_assert_eq!(signed.parsed().unwrap(), Some(remove));
        }

        // Self-friend removal is always refused at sign time.
        let self_remove = Kind::FriendRemove(FriendRemove {
            a: author_a.clone(),
            b: author_a,
            requests: Vec::new(),
        });
        let (kind, body) = self_remove.encode().unwrap();
        prop_assert!(SignedArtifact::sign(&key_a, seq, "", kind, body).is_err());

        // Unknown kinds sign and verify envelope-only, parsing to None.
        let unknown = SignedArtifact::sign(
            &key_a,
            seq,
            "",
            &unknown_kind,
            serde_json::json!({ "opaque": true }),
        )
        .unwrap();
        unknown.verify().unwrap();
        prop_assert_eq!(unknown.parsed().unwrap(), None);
        prop_assert_eq!(unknown.parsed_for_replay().unwrap(), None);
    }

    #[test]
    fn frontier_seq_zero_nfc_and_size_bounds_are_enforced(
        key_bytes in any::<[u8; 32]>(),
        hash_seed in any::<[u8; 32]>(),
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let h = hex_lower(&hash_seed);

        // seq == 0 is refused.
        prop_assert!(SignedArtifact::sign(&key, 0, "", "custom_kind", serde_json::json!({})).is_err(), "expected seq 0 to be refused");

        // Duplicate hash in `after` is refused.
        prop_assert!(
            SignedArtifact::sign_after(
                &key,
                1,
                "",
                "custom_kind",
                serde_json::json!({}),
                vec![h.clone(), h.clone()],
            )
            .is_err(),
            "expected duplicate hash in after to be refused"
        );

        // Exceeding MAX_AFTER is refused.
        let too_many: Vec<String> = (0..=MAX_AFTER)
            .map(|i| format!("{i:064x}"))
            .collect();
        prop_assert!(
            SignedArtifact::sign_after(
                &key,
                1,
                "",
                "custom_kind",
                serde_json::json!({}),
                too_many,
            )
            .is_err(),
            "expected exceeding MAX_AFTER to be refused"
        );

        // Non-NFC document media_type is refused.
        let non_nfc_doc = serde_json::json!({
            "media_type": "text/e\u{0301}",
            "content": {},
        });
        prop_assert!(SignedArtifact::sign(&key, 1, "", DOCUMENT, non_nfc_doc).is_err());

        // Oversized document content is refused.
        let huge = "a".repeat(MAX_DOCUMENT_BYTES + 1);
        let huge_doc = serde_json::json!({
            "media_type": "text/plain",
            "content": huge,
        });
        prop_assert!(SignedArtifact::sign(&key, 1, "", DOCUMENT, huge_doc).is_err());

        // signed_bytes is deterministic.
        let author = hex_lower(&key.verifying_key().to_bytes());
        let b1 = signed_bytes(&author, 1, "", "custom", &serde_json::json!({"k": 1}), &[h.clone()]).unwrap();
        let b2 = signed_bytes(&author, 1, "", "custom", &serde_json::json!({"k": 1}), &[h]).unwrap();
        prop_assert_eq!(b1, b2);
    }
}
