//! Property-based tests for `id_sync::artifact` record profiling, friend
//! request ID validation, signed artifact round-trips, and receipt symmetry.

use ed25519_dalek::SigningKey;
use id_sync::artifact::{
    DOCUMENT, Document, FRIEND_REMOVE, FriendRemove, Kind, MAX_FRIEND_REMOVE_REQUESTS,
    ProfileError, RecordProfile, SignedArtifact, TAG, Tag, is_friend_request_id, record_profile,
};
use proptest::prelude::*;

fn hex_lower(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn record_profile_partitions_every_leading_byte_cleanly(
        first in any::<u8>(),
        tail in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        prop_assert_eq!(record_profile(&[]), Err(ProfileError::Empty));

        let mut buf = Vec::with_capacity(1 + tail.len());
        buf.push(first);
        buf.extend_from_slice(&tail);

        let expected = match first {
            b'{' => Ok(RecordProfile::LegacyArtifactJson),
            0xa0..=0xbb => Ok(RecordProfile::SignedEnvelopeCbor),
            other => Err(ProfileError::Unrecognized(other)),
        };
        prop_assert_eq!(record_profile(&buf), expected);
    }

    #[test]
    fn is_friend_request_id_accepts_only_32_lowercase_hex_chars(
        raw in any::<[u8; 16]>(),
        bad in prop_oneof![
            Just(String::new()),
            "[0-9a-f]{1,31}",
            "[0-9a-f]{33,48}",
            "[0-9A-F]{32}",
            "[g-z]{32}",
        ],
    ) {
        let valid = hex_lower(&raw);
        prop_assert!(is_friend_request_id(&valid));

        let is_valid_bad = bad.len() == 32
            && bad.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        prop_assert_eq!(is_friend_request_id(&bad), is_valid_bad);
    }

    #[test]
    fn document_and_chained_tag_artifacts_round_trip_and_detect_tampering(
        key_bytes in any::<[u8; 32]>(),
        seq in 1_u64..100_000_u64,
        media_type in "[a-z]{1,12}/[a-z0-9.+-]{1,16}",
        text in "[a-zA-Z0-9 _-]{0,96}",
        subject_bytes in any::<[u8; 32]>(),
        tag_name in "[a-z0-9_-]{1,24}",
        tag_value in proptest::option::of("[a-zA-Z0-9 _-]{0,48}"),
    ) {
        let key = SigningKey::from_bytes(&key_bytes);

        let doc = Kind::Document(Document {
            media_type,
            content: serde_json::json!({ "text": text }),
        });
        let encoded_doc = doc.encode();
        prop_assert!(encoded_doc.is_ok());
        if let Ok((doc_kind, doc_body)) = encoded_doc {
            prop_assert_eq!(doc_kind, DOCUMENT);
            let signed_doc = SignedArtifact::sign(&key, seq, "", doc_kind, doc_body);
            prop_assert!(signed_doc.is_ok());
            if let Ok(signed_doc) = signed_doc {
                prop_assert!(signed_doc.verify().is_ok());
                prop_assert_eq!(signed_doc.parsed().ok(), Some(Some(doc.clone())));
                prop_assert_eq!(signed_doc.parsed_for_replay().ok(), Some(Some(doc)));

                let json_bytes = serde_json::to_vec(&signed_doc);
                prop_assert!(json_bytes.is_ok());
                if let Ok(json_bytes) = json_bytes {
                    prop_assert_eq!(
                        record_profile(&json_bytes),
                        Ok(RecordProfile::LegacyArtifactJson)
                    );
                    let decoded = serde_json::from_slice::<SignedArtifact>(&json_bytes);
                    prop_assert_eq!(decoded.ok(), Some(signed_doc.clone()));
                }

                let tag = Kind::Tag(Tag {
                    subject: hex_lower(&subject_bytes),
                    name: tag_name,
                    value: tag_value,
                });
                let encoded_tag = tag.encode();
                prop_assert!(encoded_tag.is_ok());
                if let Ok((tag_kind, tag_body)) = encoded_tag {
                    prop_assert_eq!(tag_kind, TAG);
                    let signed_tag =
                        SignedArtifact::sign(&key, seq + 1, &signed_doc.hash, tag_kind, tag_body);
                    prop_assert!(signed_tag.is_ok());
                    if let Ok(mut signed_tag) = signed_tag {
                        prop_assert!(signed_tag.verify().is_ok());
                        prop_assert_eq!(signed_tag.parsed().ok(), Some(Some(tag)));

                        // Mutating seq breaks verification.
                        signed_tag.seq = signed_tag.seq.wrapping_add(1);
                        prop_assert!(signed_tag.verify().is_err());
                    }
                }
            }
        }
    }

    #[test]
    fn friend_remove_enforces_symmetry_and_unknown_kinds_parse_to_none(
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

        let mut reqs: Vec<String> = req_raws.iter().map(|r| hex_lower(r)).collect();
        reqs.sort();
        reqs.dedup();

        if author_a != author_b {
            let remove = Kind::FriendRemove(FriendRemove {
                a: author_a.clone(),
                b: author_b,
                requests: reqs,
            });
            let encoded = remove.encode();
            prop_assert!(encoded.is_ok());
            if let Ok((kind, body)) = encoded {
                prop_assert_eq!(kind, FRIEND_REMOVE);
                let signed = SignedArtifact::sign(&key_a, seq, "", kind, body);
                prop_assert!(signed.is_ok());
                if let Ok(signed) = signed {
                    prop_assert!(signed.verify().is_ok());
                    prop_assert_eq!(signed.parsed().ok(), Some(Some(remove)));
                }
            }
        }

        // Self-removal must always fail at sign time.
        let self_remove = Kind::FriendRemove(FriendRemove {
            a: author_a.clone(),
            b: author_a,
            requests: Vec::new(),
        });
        let encoded_self = self_remove.encode();
        prop_assert!(encoded_self.is_ok());
        if let Ok((kind, body)) = encoded_self {
            prop_assert!(SignedArtifact::sign(&key_a, seq, "", kind, body).is_err());
        }

        // Unknown kinds verify envelope-only and parse to Ok(None).
        let signed_unknown = SignedArtifact::sign(
            &key_a,
            seq,
            "",
            &unknown_kind,
            serde_json::json!({ "ok": true }),
        );
        prop_assert!(signed_unknown.is_ok());
        if let Ok(signed_unknown) = signed_unknown {
            prop_assert!(signed_unknown.verify().is_ok());
            prop_assert_eq!(signed_unknown.parsed().ok(), Some(None));
        }
    }
}
