//! Property-based audit tests for `id_worlds::shell_listing::verification`.
//!
//! Audited module: `pkgs/id/crates/id-worlds/src/shell_listing/verification.rs`.
//! Run: `gemini-id-worlds-audit-20261230-005007` (Refs #20785).

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramSpec, export};
use id_worlds::shell_listing::{
    ListingArtifact, ListingContractPin, ListingError, REPRODUCED_OUTCOME,
    SHELL_VERIFICATION_CATEGORY, SHELL_VERIFICATION_PROFILE, SHELL_VERIFICATION_PROFILE_VERSION,
    ShellVerification, publish_verification, read_verification,
};
use proptest::prelude::*;

fn blake3_digest(bytes: &[u8]) -> String {
    format!("blake3:{}", blake3::hash(bytes).to_hex())
}

fn ident_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{1,14}"
}

fn valid_verification_strategy() -> impl Strategy<Value = ShellVerification> {
    (
        ident_strategy(),
        ident_strategy(),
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

fn non_verification_category_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{3,20}".prop_filter("must not equal verification category", |cat| {
        cat != SHELL_VERIFICATION_CATEGORY
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_publish_read_verification_preserves_verifier_hex_and_content_hash_determinism(
        verification in valid_verification_strategy(),
        bundle_version in 1u64..10_000u64,
        key_seed_a in any::<[u8; 32]>(),
        key_seed_b in any::<[u8; 32]>(),
    ) {
        prop_assume!(key_seed_a != key_seed_b);

        let key_a = SigningKey::from_bytes(&key_seed_a);
        let key_b = SigningKey::from_bytes(&key_seed_b);

        let Ok(bundle_a1) = publish_verification(&verification, bundle_version, &key_a) else {
            return Err(TestCaseError::fail("first publish_verification failed"));
        };
        let Ok(bundle_a2) = publish_verification(&verification, bundle_version, &key_a) else {
            return Err(TestCaseError::fail("second publish_verification failed"));
        };
        let Ok(bundle_b) = publish_verification(&verification, bundle_version, &key_b) else {
            return Err(TestCaseError::fail("distinct-key publish_verification failed"));
        };

        let Ok(signed_a1) = read_verification(&bundle_a1.to_bytes()) else {
            return Err(TestCaseError::fail("read_verification failed on bundle_a1"));
        };
        let Ok(signed_a2) = read_verification(&bundle_a2.to_bytes()) else {
            return Err(TestCaseError::fail("read_verification failed on bundle_a2"));
        };
        let Ok(signed_b) = read_verification(&bundle_b.to_bytes()) else {
            return Err(TestCaseError::fail("read_verification failed on bundle_b"));
        };

        prop_assert_eq!(&signed_a1, &signed_a2);
        prop_assert_eq!(&signed_a1.verification, &verification);
        prop_assert_eq!(&signed_b.verification, &verification);
        prop_assert_ne!(&signed_a1.verifier, &signed_b.verifier);
        prop_assert_eq!(signed_a1.verifier.len(), 64);
        prop_assert!(
            signed_a1
                .verifier
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        );
    }

    #[test]
    fn prop_read_verification_rejects_non_verification_category_bundles(
        verification in valid_verification_strategy(),
        wrong_category in non_verification_category_strategy(),
        bundle_version in 1u64..10_000u64,
        key_seed in any::<[u8; 32]>(),
    ) {
        let Ok(payload) = verification.to_bytes() else {
            return Err(TestCaseError::fail("to_bytes failed for valid verification"));
        };
        let key = SigningKey::from_bytes(&key_seed);
        let categories = [wrong_category.as_str()];
        let Ok(bundle) = export(
            payload,
            ProgramSpec {
                name: "shell-verification:wrong-category",
                version: bundle_version,
                licence: None,
                description: Some("non-verification category test bundle"),
                categories: &categories,
                http_fetch_sources: &[],
                level: None,
            },
            &key,
        ) else {
            return Err(TestCaseError::fail("program_bundle::export failed"));
        };

        let res = read_verification(&bundle.to_bytes());
        prop_assert!(matches!(res, Err(ListingError::NotAVerification)));
    }

    #[test]
    fn prop_verification_parse_rejects_uppercase_short_and_unprefixed_digests(
        verification in valid_verification_strategy(),
        field_idx in 0u8..3u8,
        corruption_kind in 0u8..3u8,
        key_seed in any::<[u8; 32]>(),
    ) {
        let mut mutated = verification;
        let target = match field_idx {
            0 => &mut mutated.artifact.digest,
            1 => &mut mutated.contract.digest,
            _ => &mut mutated.report,
        };

        match corruption_kind {
            0 => {
                // Uppercase hex after blake3: prefix violates lower-case hex rule.
                let hex_part = target.trim_start_matches("blake3:").to_ascii_uppercase();
                // Ensure at least one ASCII letter so uppercase differs from lowercase.
                let forced_upper = format!("A{}", &hex_part[1..]);
                *target = format!("blake3:{forced_upper}");
            }
            1 => {
                // Missing blake3: prefix.
                *target = target.trim_start_matches("blake3:").to_owned();
            }
            _ => {
                // Truncated to 63 hex chars.
                let hex_part = target.trim_start_matches("blake3:");
                *target = format!("blake3:{}", &hex_part[..63]);
            }
        }

        let Ok(raw_json) = mutated.to_bytes() else {
            return Err(TestCaseError::fail("to_bytes failed on mutated verification"));
        };
        prop_assert!(matches!(
            ShellVerification::parse(&raw_json),
            Err(ListingError::Malformed(_))
        ));

        let key = SigningKey::from_bytes(&key_seed);
        prop_assert!(matches!(
            publish_verification(&mutated, 1, &key),
            Err(ListingError::Malformed(_))
        ));
    }

    #[test]
    fn prop_read_verification_detects_single_byte_tampering_anywhere_in_bundle(
        verification in valid_verification_strategy(),
        bundle_version in 1u64..10_000u64,
        key_seed in any::<[u8; 32]>(),
        offset_seed in any::<usize>(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let Ok(bundle) = publish_verification(&verification, bundle_version, &key) else {
            return Err(TestCaseError::fail("publish_verification failed"));
        };

        let mut raw = bundle.to_bytes();
        prop_assume!(!raw.is_empty());
        let idx = offset_seed % raw.len();
        raw[idx] ^= 0x01;

        prop_assert!(read_verification(&raw).is_err());
    }
}

fn baseline_verification() -> ShellVerification {
    ShellVerification {
        profile: SHELL_VERIFICATION_PROFILE.to_owned(),
        profile_version: SHELL_VERIFICATION_PROFILE_VERSION,
        artifact: ListingArtifact {
            name: "demo-shell".to_owned(),
            version: "1.0.0".to_owned(),
            digest: blake3_digest(b"artifact-bytes"),
        },
        contract: ListingContractPin {
            version: 1,
            revision: 0,
            digest: blake3_digest(b"contract-bytes"),
        },
        report: blake3_digest(b"report-bytes"),
        outcome: REPRODUCED_OUTCOME.to_owned(),
    }
}

#[test]
fn whitespace_only_artifact_name_or_version_rejected_by_parse_and_publish() {
    let key = SigningKey::from_bytes(&[42u8; 32]);

    let mut blank_name = baseline_verification();
    blank_name.artifact.name = "   \t\n ".to_owned();
    if let Ok(bytes) = blank_name.to_bytes() {
        assert!(matches!(
            ShellVerification::parse(&bytes),
            Err(ListingError::Malformed(_))
        ));
    }
    assert!(matches!(
        publish_verification(&blank_name, 1, &key),
        Err(ListingError::Malformed(_))
    ));

    let mut blank_version = baseline_verification();
    blank_version.artifact.version = "  ".to_owned();
    if let Ok(bytes) = blank_version.to_bytes() {
        assert!(matches!(
            ShellVerification::parse(&bytes),
            Err(ListingError::Malformed(_))
        ));
    }
    assert!(matches!(
        publish_verification(&blank_version, 1, &key),
        Err(ListingError::Malformed(_))
    ));
}

#[test]
fn unknown_outcome_or_profile_version_mismatch_rejected() {
    let key = SigningKey::from_bytes(&[99u8; 32]);

    let mut bad_outcome = baseline_verification();
    bad_outcome.outcome = "failed".to_owned();
    if let Ok(bytes) = bad_outcome.to_bytes() {
        assert!(matches!(
            ShellVerification::parse(&bytes),
            Err(ListingError::Malformed(_))
        ));
    }
    assert!(matches!(
        publish_verification(&bad_outcome, 1, &key),
        Err(ListingError::Malformed(_))
    ));

    let mut bad_version = baseline_verification();
    bad_version.profile_version = SHELL_VERIFICATION_PROFILE_VERSION.saturating_add(1);
    if let Ok(bytes) = bad_version.to_bytes() {
        assert!(matches!(
            ShellVerification::parse(&bytes),
            Err(ListingError::Malformed(_))
        ));
    }
    assert!(matches!(
        publish_verification(&bad_version, 1, &key),
        Err(ListingError::Malformed(_))
    ));
}
