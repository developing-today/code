//! Property-based tests for `id_sync::old_bytes`.
//!
//! Covers `verify_record` across both `RecordProfile::LegacyArtifactJson` and
//! `RecordProfile::SignedEnvelopeCbor`, exact original-byte and BLAKE3 digest
//! preservation, `VerifiedRecord::derive` provenance and error propagation,
//! `DerivedView::derived_from` cross-record isolation, `OldBytesError::TooLarge`
//! size-bound precedence, `OldBytesError::Profile` for empty/unrecognized
//! leading bytes, `OldBytesError::Malformed` for truncated inputs, and
//! `OldBytesError::Unverified` for tampered payloads.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_sync::artifact::{ProfileError, RecordProfile, SignedArtifact};
use id_sync::old_bytes::{MAX_RECORD_BYTES, OldBytesError, verify_record};
use proptest::prelude::*;

#[test]
fn verify_record_rejects_oversized_and_empty_inputs_with_display_messages() {
    let dispatch = ProfileDispatch::default();

    let oversized = vec![b'{'; MAX_RECORD_BYTES + 1];
    assert_eq!(
        verify_record(&oversized, &dispatch),
        Err(OldBytesError::TooLarge)
    );
    assert_eq!(
        verify_record(&[], &dispatch),
        Err(OldBytesError::Profile(ProfileError::Empty))
    );

    for err in [
        OldBytesError::TooLarge,
        OldBytesError::Profile(ProfileError::Empty),
        OldBytesError::Profile(ProfileError::Unrecognized(0x20)),
        OldBytesError::Malformed("bad".to_owned()),
        OldBytesError::NotCanonical,
        OldBytesError::Unverified("sig".to_owned()),
    ] {
        assert!(!err.to_string().is_empty());
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn legacy_artifact_json_verifies_preserves_bytes_and_derives_with_provenance(
        key_seed in 1u8..=250u8,
        kind in "[a-z][a-z0-9._-]{1,20}",
        title in "[A-Za-z0-9 _.-]{1,32}",
        other_title in "[A-Za-z0-9 _.-]{1,32}",
        count in any::<u64>(),
    ) {
        prop_assume!(title != other_title);
        let dispatch = ProfileDispatch::default();
        let sk = SigningKey::from_bytes(&[key_seed; 32]);

        let artifact = SignedArtifact::sign(
            &sk,
            1,
            "",
            &kind,
            serde_json::json!({ "title": title, "count": count }),
        )
        .unwrap();
        let bytes = serde_json::to_vec(&artifact).unwrap();

        let record = verify_record(&bytes, &dispatch).unwrap();
        prop_assert_eq!(record.profile(), RecordProfile::LegacyArtifactJson);
        let bytes_digest = blake3::hash(&bytes);
        prop_assert_eq!(record.digest(), bytes_digest.as_bytes());
        prop_assert_eq!(record.original(), bytes.as_slice());

        // Derivation preserves source provenance and leaves original bytes untouched.
        let view = record
            .derive("artifact-json-to-value/v1", |profile, orig| {
                if profile != RecordProfile::LegacyArtifactJson {
                    return Err("wrong profile");
                }
                serde_json::from_slice::<serde_json::Value>(orig).map_err(|_| "parse")
            })
            .unwrap();
        prop_assert!(view.derived_from(&record));
        prop_assert_eq!(view.source_profile, RecordProfile::LegacyArtifactJson);
        prop_assert_eq!(&view.source_digest, record.digest());
        prop_assert_eq!(view.derivation, "artifact-json-to-value/v1");
        prop_assert_eq!(record.original(), bytes.as_slice());

        // Failing derivation propagates the caller's error cleanly.
        let failed: Result<_, &str> = record.derive::<(), &str>("fail/v1", |_, _| Err("boom"));
        prop_assert_eq!(failed, Err("boom"));

        // Distinct record does not match the first record's derived view.
        let other = SignedArtifact::sign(
            &sk,
            1,
            "",
            &kind,
            serde_json::json!({ "title": other_title, "count": count }),
        )
        .unwrap();
        let other_bytes = serde_json::to_vec(&other).unwrap();
        let other_record = verify_record(&other_bytes, &dispatch).unwrap();
        prop_assert!(!view.derived_from(&other_record));

        // Tampering with the serialized artifact's payload breaks verification.
        let mut tampered_val: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        if let Some(obj) = tampered_val.as_object_mut() {
            obj.insert(
                "body".to_owned(),
                serde_json::json!({ "title": other_title, "count": count.wrapping_add(1) }),
            );
        }
        let tampered_bytes = serde_json::to_vec(&tampered_val).unwrap();
        prop_assert!(matches!(
            verify_record(&tampered_bytes, &dispatch),
            Err(OldBytesError::Unverified(_))
        ));

        // Truncated JSON fails as Malformed.
        let cut = (bytes.len() / 2).max(1);
        prop_assert!(matches!(
            verify_record(&bytes[..cut], &dispatch),
            Err(OldBytesError::Malformed(_))
        ));
    }

    #[test]
    fn signed_envelope_cbor_verifies_preserves_bytes_and_derives_with_provenance(
        key_seed in 1u8..=250u8,
        domain in "[a-z][a-z0-9./_-]{1,20}",
        context in "[a-z][a-z0-9./_-]{1,20}",
        signer_id in "[a-z][a-z0-9_-]{1,16}",
        payload in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        let dispatch = ProfileDispatch::default();
        let sk = SigningKey::from_bytes(&[key_seed; 32]);

        let body = Body {
            domain,
            context,
            subject: None,
            graph: None,
            predecessor: None,
            signer_id,
            key: sk.verifying_key().to_bytes(),
            suite: SUITE_ED25519.to_owned(),
            payload_id: PayloadId::of(HashProfile::RawBlake3_256, &payload).unwrap(),
            payload_length: u64::try_from(payload.len()).unwrap(),
        };
        let env = Envelope::sign(body, payload.clone(), &sk).unwrap();
        let bytes = env.canonical_bytes().unwrap();

        let record = verify_record(&bytes, &dispatch).unwrap();
        prop_assert_eq!(record.profile(), RecordProfile::SignedEnvelopeCbor);
        let bytes_digest = blake3::hash(&bytes);
        prop_assert_eq!(record.digest(), bytes_digest.as_bytes());
        prop_assert_eq!(record.original(), bytes.as_slice());

        let view = record
            .derive("envelope-cbor-len/v1", |profile, orig| {
                if profile != RecordProfile::SignedEnvelopeCbor {
                    return Err("wrong profile");
                }
                Ok::<usize, &str>(orig.len())
            })
            .unwrap();
        prop_assert!(view.derived_from(&record));
        prop_assert_eq!(view.view, bytes.len());
        prop_assert_eq!(record.original(), bytes.as_slice());

        // Truncating a CBOR envelope fails before verification as Malformed.
        let cut = (bytes.len() / 2).max(1);
        prop_assert!(matches!(
            verify_record(&bytes[..cut], &dispatch),
            Err(OldBytesError::Malformed(_))
        ));
    }

    #[test]
    fn unrecognized_leading_byte_fails_at_profile_dispatch(
        lead in any::<u8>().prop_filter("not JSON object or CBOR map", |&b| {
            b != b'{' && !(0xa0..=0xbb).contains(&b)
        }),
        tail in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let mut bytes = Vec::with_capacity(1 + tail.len());
        bytes.push(lead);
        bytes.extend_from_slice(&tail);

        prop_assert_eq!(
            verify_record(&bytes, &ProfileDispatch::default()),
            Err(OldBytesError::Profile(ProfileError::Unrecognized(lead)))
        );
    }
}
