//! Property-based tests for `shell_listing::verification` bundle sealing,
//! strict JSON parsing, digest validation, and tamper detection (Refs #20785).

#![allow(missing_docs)]

use ed25519_dalek::SigningKey;
use id_worlds::shell_listing::{
    ListingArtifact, ListingContractPin, ListingError, REPRODUCED_OUTCOME,
    SHELL_VERIFICATION_CATEGORY, SHELL_VERIFICATION_PROFILE, SHELL_VERIFICATION_PROFILE_VERSION,
    ShellVerification, publish_verification, read_verification,
};
use proptest::prelude::*;

fn blake3_digest(bytes: &[u8]) -> String {
    format!("blake3:{}", blake3::hash(bytes).to_hex())
}

fn non_blank_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{0,15}"
}

fn valid_verification_strategy() -> impl Strategy<Value = ShellVerification> {
    (
        non_blank_ident(),
        non_blank_ident(),
        prop::collection::vec(any::<u8>(), 1..=32),
        any::<u32>(),
        any::<u32>(),
        prop::collection::vec(any::<u8>(), 1..=32),
        prop::collection::vec(any::<u8>(), 1..=32),
    )
        .prop_map(
            |(name, version, art_bytes, c_ver, c_rev, c_bytes, r_bytes)| ShellVerification {
                profile: SHELL_VERIFICATION_PROFILE.to_owned(),
                profile_version: SHELL_VERIFICATION_PROFILE_VERSION,
                artifact: ListingArtifact {
                    name,
                    version,
                    digest: blake3_digest(&art_bytes),
                },
                contract: ListingContractPin {
                    version: c_ver,
                    revision: c_rev,
                    digest: blake3_digest(&c_bytes),
                },
                report: blake3_digest(&r_bytes),
                outcome: REPRODUCED_OUTCOME.to_owned(),
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_publish_and_read_verification_bundle_roundtrip(
        verification in valid_verification_strategy(),
        bundle_version in 1u64..10_000u64,
        key_seed in any::<[u8; 32]>(),
    ) {
        let signing_key = SigningKey::from_bytes(&key_seed);
        let Ok(bundle) = publish_verification(&verification, bundle_version, &signing_key) else {
            return Err(TestCaseError::fail("publish_verification failed for valid input"));
        };
        prop_assert!(
            bundle
                .manifest()
                .categories
                .iter()
                .any(|category| category == SHELL_VERIFICATION_CATEGORY)
        );

        let raw = bundle.to_bytes();
        let Ok(signed) = read_verification(&raw) else {
            return Err(TestCaseError::fail("read_verification failed for freshly published bundle"));
        };
        prop_assert_eq!(signed.verification, verification);
        prop_assert!(!signed.verifier.is_empty());
        prop_assert!(!signed.content_hash.is_empty());
    }

    #[test]
    fn prop_verification_parse_rejects_unknown_fields_and_duplicate_keys(
        verification in valid_verification_strategy(),
    ) {
        let Ok(bytes) = verification.to_bytes() else {
            return Err(TestCaseError::fail("to_bytes failed"));
        };
        let Ok(json_text) = String::from_utf8(bytes) else {
            return Err(TestCaseError::fail("to_bytes produced non-UTF8"));
        };
        let Some(pos) = json_text.rfind('}') else {
            return Err(TestCaseError::fail("missing closing brace"));
        };

        let with_unknown = format!("{}, \"unexpected_extra\": true}}", &json_text[..pos]);
        prop_assert!(matches!(
            ShellVerification::parse(with_unknown.as_bytes()),
            Err(ListingError::Malformed(_))
        ));

        let with_duplicate = format!(
            "{}, \"outcome\": \"{REPRODUCED_OUTCOME}\"}}",
            &json_text[..pos]
        );
        prop_assert!(matches!(
            ShellVerification::parse(with_duplicate.as_bytes()),
            Err(ListingError::Malformed(_))
        ));
    }

    #[test]
    fn prop_verification_rejects_bad_digests_blank_names_and_wrong_profile(
        verification in valid_verification_strategy(),
        field_selector in 0u8..7u8,
        key_seed in any::<[u8; 32]>(),
    ) {
        let mut mutated = verification;
        match field_selector {
            0 => mutated.profile = "wrong-profile".to_owned(),
            1 => mutated.profile_version = SHELL_VERIFICATION_PROFILE_VERSION.wrapping_add(1),
            2 => mutated.outcome = "failed".to_owned(),
            3 => mutated.artifact.name = "   \t ".to_owned(),
            4 => mutated.artifact.version = " \n ".to_owned(),
            5 => mutated.artifact.digest = mutated.artifact.digest.to_ascii_uppercase(),
            _ => mutated.report = "sha256:0000".to_owned(),
        }

        let Ok(bytes) = mutated.to_bytes() else {
            return Err(TestCaseError::fail("to_bytes failed on mutated struct"));
        };
        prop_assert!(matches!(
            ShellVerification::parse(&bytes),
            Err(ListingError::Malformed(_))
        ));

        let signing_key = SigningKey::from_bytes(&key_seed);
        prop_assert!(matches!(
            publish_verification(&mutated, 1, &signing_key),
            Err(ListingError::Malformed(_))
        ));
    }

    #[test]
    fn prop_read_verification_rejects_single_bit_tampering(
        verification in valid_verification_strategy(),
        key_seed in any::<[u8; 32]>(),
        flip_index in any::<usize>(),
        bit in 0u8..8u8,
    ) {
        let signing_key = SigningKey::from_bytes(&key_seed);
        let Ok(bundle) = publish_verification(&verification, 1, &signing_key) else {
            return Err(TestCaseError::fail("publish_verification failed"));
        };
        let mut raw = bundle.to_bytes();
        prop_assume!(!raw.is_empty());
        let idx = flip_index % raw.len();
        raw[idx] ^= 1u8 << bit;
        prop_assert!(read_verification(&raw).is_err());
    }
}
