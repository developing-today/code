//! Property-based tests for [`id_sync::artifact`].
//!
//! Covers [`record_profile`] first-byte dispatch partitioning and [`ProfileError`]
//! formatting, [`is_friend_request_id`] strict 32-char lowercase hex validation,
//! and [`SignedArtifact`] signing, `verify()`, `parsed()`, JSON round-trip, and
//! tamper rejection for [`Kind::Document`].

use ed25519_dalek::SigningKey;
use id_sync::artifact::{
    DOCUMENT, Document, Kind, LEGACY_PROFILE, PULL_ALPN, PUSH_ALPN, ProfileError, RecordProfile,
    SignedArtifact, is_friend_request_id, record_profile,
};
use proptest::prelude::*;

/// Builds a 32-byte signing key seed strategy.
fn arb_seed32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

/// Builds a valid 32-character lowercase hexadecimal string.
fn arb_hex32() -> impl Strategy<Value = String> {
    "[0-9a-f]{32}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn record_profile_dispatch_partition_and_error_display(
        first_byte in any::<u8>(),
        tail in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        prop_assert_eq!(PUSH_ALPN, b"/id-artifact-push/1");
        prop_assert_eq!(PULL_ALPN, b"/id-artifact-pull/1");
        prop_assert_eq!(LEGACY_PROFILE, "id-artifact-serde-json/v1");

        let empty_err = record_profile(&[]);
        prop_assert_eq!(empty_err, Err(ProfileError::Empty));
        prop_assert!(!ProfileError::Empty.to_string().is_empty());

        let mut bytes = Vec::with_capacity(1 + tail.len());
        bytes.push(first_byte);
        bytes.extend_from_slice(&tail);

        let res = record_profile(&bytes);
        match first_byte {
            b'{' => prop_assert_eq!(res, Ok(RecordProfile::LegacyArtifactJson)),
            0xa0..=0xbb => prop_assert_eq!(res, Ok(RecordProfile::SignedEnvelopeCbor)),
            other => {
                prop_assert_eq!(res, Err(ProfileError::Unrecognized(other)));
                prop_assert!(!ProfileError::Unrecognized(other).to_string().is_empty());
            }
        }
    }

    #[test]
    fn is_friend_request_id_strict_32_lowercase_hex_predicate(
        valid in arb_hex32(),
        short in "[0-9a-f]{0,31}",
        long in "[0-9a-f]{33,48}",
        upper_pos in 0usize..32usize,
    ) {
        prop_assert!(is_friend_request_id(&valid));
        prop_assert!(!is_friend_request_id(&short));
        prop_assert!(!is_friend_request_id(&long));

        // Replacing one char with an uppercase hex or non-hex char must fail.
        let mut non_hex = valid.clone().into_bytes();
        non_hex[upper_pos] = b'g';
        let Ok(non_hex_str) = String::from_utf8(non_hex) else {
            return Err(TestCaseError::fail("non_hex UTF-8 conversion failed"));
        };
        prop_assert!(!is_friend_request_id(&non_hex_str));

        // Any string containing an uppercase A-F must fail.
        let mut upper = valid.into_bytes();
        upper[upper_pos] = b'A';
        let Ok(upper_str) = String::from_utf8(upper) else {
            return Err(TestCaseError::fail("upper UTF-8 conversion failed"));
        };
        prop_assert!(!is_friend_request_id(&upper_str));
    }

    #[test]
    fn signed_artifact_document_sign_verify_parsed_and_tamper_rejection(
        seed in arb_seed32(),
        media_sub in "[a-z0-9.+-]{1,12}",
        payload_text in "[a-zA-Z0-9 _.:-]{0,48}",
    ) {
        let key = SigningKey::from_bytes(&seed);
        let doc = Document {
            media_type: format!("application/{media_sub}"),
            content: serde_json::json!({ "text": payload_text }),
        };
        let kind = Kind::Document(doc);
        let Ok((kind_name, body_val)) = kind.encode() else {
            return Err(TestCaseError::fail("Kind::Document::encode failed"));
        };
        prop_assert_eq!(kind_name, DOCUMENT);

        // Sequence 0 must be rejected.
        prop_assert!(SignedArtifact::sign(&key, 0, "", kind_name, body_val.clone()).is_err());

        // Sequence 1 with empty prev succeeds and verifies.
        let Ok(artifact) = SignedArtifact::sign(&key, 1, "", kind_name, body_val) else {
            return Err(TestCaseError::fail("SignedArtifact::sign(seq=1) failed"));
        };
        prop_assert!(artifact.verify().is_ok());
        prop_assert_eq!(artifact.seq, 1);

        let Ok(parsed) = artifact.parsed() else {
            return Err(TestCaseError::fail("SignedArtifact::parsed failed"));
        };
        prop_assert_eq!(parsed, Some(kind));

        // JSON serialization starts with '{' -> LegacyArtifactJson profile.
        let Ok(json_bytes) = serde_json::to_vec(&artifact) else {
            return Err(TestCaseError::fail("SignedArtifact JSON serialize failed"));
        };
        prop_assert_eq!(record_profile(&json_bytes), Ok(RecordProfile::LegacyArtifactJson));
        let Ok(roundtripped) = serde_json::from_slice::<SignedArtifact>(&json_bytes) else {
            return Err(TestCaseError::fail("SignedArtifact JSON deserialize failed"));
        };
        prop_assert_eq!(&roundtripped, &artifact);

        // Tampering with seq must fail verification.
        let mut tampered_seq = artifact.clone();
        tampered_seq.seq = 2;
        prop_assert!(tampered_seq.verify().is_err());

        // Tampering with signature must fail verification.
        let mut tampered_sig = artifact;
        tampered_sig.signature = String::from("0").repeat(128);
        prop_assert!(tampered_sig.verify().is_err());
    }
}
