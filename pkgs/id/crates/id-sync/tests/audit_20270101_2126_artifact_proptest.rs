//! Property-based tests for `id_sync::artifact` pure contracts and serde round-trips.

use id_sync::artifact::{
    Document, FriendRemove, HomeDeclared, HomeServer, ProfileError, RecordProfile, Tag,
    is_friend_request_id, record_profile, signed_bytes,
};
use proptest::prelude::*;

fn hex_string(len: usize) -> impl Strategy<Value = String> {
    proptest::collection::vec(
        prop_oneof![(b'0'..=b'9'), (b'a'..=b'f')],
        len,
    )
    .prop_map(|bytes| String::from_utf8(bytes).unwrap_or_default())
}

proptest! {
    #[test]
    fn record_profile_dispatches_json_and_cbor_without_overlap(byte in any::<u8>(), tail in proptest::collection::vec(any::<u8>(), 0..32)) {
        let mut buf = Vec::with_capacity(1 + tail.len());
        buf.push(byte);
        buf.extend_from_slice(&tail);
        let got = record_profile(&buf);
        match byte {
            b'{' => prop_assert_eq!(got, Ok(RecordProfile::LegacyArtifactJson)),
            0xa0..=0xbb => prop_assert_eq!(got, Ok(RecordProfile::SignedEnvelopeCbor)),
            other => prop_assert_eq!(got, Err(ProfileError::Unrecognized(other))),
        }
    }

    #[test]
    fn is_friend_request_id_accepts_exact_lowercase_32_hex(id in hex_string(32)) {
        prop_assert!(is_friend_request_id(&id));
        let upper = id.to_ascii_uppercase();
        if upper != id {
            prop_assert!(!is_friend_request_id(&upper));
        }
    }

    #[test]
    fn is_friend_request_id_rejects_wrong_lengths(text in "[0-9a-f]{0,64}") {
        if text.len() != 32 {
            prop_assert!(!is_friend_request_id(&text));
        }
    }

    #[test]
    fn signed_bytes_is_deterministic_json_object(
        author in "[a-z0-9]{1,32}",
        seq in any::<u64>(),
        prev in "[0-9a-f]{0,64}",
        kind in "[a-z_]{1,24}",
        after in proptest::collection::vec("[0-9a-f]{0,16}", 0..4),
    ) {
        let body = serde_json::json!({ "seq": seq, "kind": kind });
        let first = signed_bytes(&author, seq, &prev, &kind, &body, &after);
        let second = signed_bytes(&author, seq, &prev, &kind, &body, &after);
        prop_assert!(first.is_ok());
        prop_assert_eq!(first.ok(), second.ok());
    }

    #[test]
    fn friend_remove_serde_roundtrip(
        a in "[a-z0-9]{1,32}",
        b in "[a-z0-9]{1,32}",
        requests in proptest::collection::vec(hex_string(32), 0..4),
    ) {
        let original = FriendRemove { a, b, requests };
        let encoded = serde_json::to_vec(&original);
        prop_assert!(encoded.is_ok());
        if let Ok(bytes) = encoded {
            let decoded: Result<FriendRemove, _> = serde_json::from_slice(&bytes);
            prop_assert_eq!(decoded.ok(), Some(original));
        }
    }

    #[test]
    fn home_declared_serde_roundtrip(
        account in "[a-z0-9]{1,32}",
        servers in proptest::collection::vec(("[a-z0-9]{1,32}", "[a-z0-9_-]{1,24}"), 0..4),
    ) {
        let original = HomeDeclared {
            account,
            servers: servers
                .into_iter()
                .map(|(endpoint, world_id)| HomeServer { endpoint, world_id })
                .collect(),
        };
        let encoded = serde_json::to_vec(&original);
        prop_assert!(encoded.is_ok());
        if let Ok(bytes) = encoded {
            let decoded: Result<HomeDeclared, _> = serde_json::from_slice(&bytes);
            prop_assert_eq!(decoded.ok(), Some(original));
        }
    }

    #[test]
    fn document_and_tag_serde_roundtrip(
        media_type in "[a-z]{1,12}/[a-z]{1,12}",
        subject in hex_string(64),
        name in "[a-z_]{1,16}",
        value in prop::option::of("[a-z0-9_-]{0,24}"),
    ) {
        let doc = Document {
            media_type,
            content: serde_json::json!({ "ok": true }),
        };
        let doc_bytes = serde_json::to_vec(&doc);
        prop_assert!(doc_bytes.is_ok());
        if let Ok(bytes) = doc_bytes {
            let decoded: Result<Document, _> = serde_json::from_slice(&bytes);
            prop_assert_eq!(decoded.ok(), Some(doc));
        }

        let tag = Tag {
            subject,
            name,
            value,
        };
        let tag_bytes = serde_json::to_vec(&tag);
        prop_assert!(tag_bytes.is_ok());
        if let Ok(bytes) = tag_bytes {
            let decoded: Result<Tag, _> = serde_json::from_slice(&bytes);
            prop_assert_eq!(decoded.ok(), Some(tag));
        }
    }
}

#[test]
fn record_profile_empty_returns_empty_error() {
    assert_eq!(record_profile(&[]), Err(ProfileError::Empty));
}
