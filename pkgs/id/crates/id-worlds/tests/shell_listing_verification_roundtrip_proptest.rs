//! Property-based tests for `id_worlds::shell_listing` independent verification
//! parsing, bundle sealing, round-tripping, and refusal contracts (Refs #20785).

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramSpec, export};
use id_worlds::shell_listing::{
    ListingArtifact, ListingContractPin, ListingError, REPRODUCED_OUTCOME,
    SHELL_VERIFICATION_PROFILE, SHELL_VERIFICATION_PROFILE_VERSION, ShellVerification,
    publish_verification, read_verification,
};
use proptest::prelude::*;

fn arb_blake3_digest() -> impl Strategy<Value = String> {
    "[0-9a-f]{64}".prop_map(|hex| format!("blake3:{hex}"))
}

fn arb_valid_verification() -> impl Strategy<Value = ShellVerification> {
    (
        "[a-z][a-z0-9-]{0,15}",
        "[0-9]{1,3}\\.[0-9]{1,3}",
        arb_blake3_digest(),
        1u32..=100,
        0u32..=100,
        arb_blake3_digest(),
        arb_blake3_digest(),
    )
        .prop_map(
            |(name, version, art_digest, c_ver, c_rev, c_digest, report)| ShellVerification {
                profile: SHELL_VERIFICATION_PROFILE.to_owned(),
                profile_version: SHELL_VERIFICATION_PROFILE_VERSION,
                artifact: ListingArtifact {
                    name,
                    version,
                    digest: art_digest,
                },
                contract: ListingContractPin {
                    version: c_ver,
                    revision: c_rev,
                    digest: c_digest,
                },
                report,
                outcome: REPRODUCED_OUTCOME.to_owned(),
            },
        )
}

proptest! {
    #[test]
    fn publish_and_read_verification_roundtrip_preserves_document_and_verifier(
        verification in arb_valid_verification(),
        bundle_version in 1u64..=1000,
        key_seed in any::<[u8; 32]>(),
    ) {
        let raw_bytes = verification.to_bytes();
        prop_assert!(raw_bytes.is_ok());
        if let Ok(bytes) = raw_bytes {
            let parsed = ShellVerification::parse(&bytes);
            prop_assert!(parsed.is_ok());
            if let Ok(doc) = parsed {
                prop_assert_eq!(&doc, &verification);
            }
        }

        let key = SigningKey::from_bytes(&key_seed);
        let bundle_res = publish_verification(&verification, bundle_version, &key);
        prop_assert!(bundle_res.is_ok());
        if let Ok(bundle) = bundle_res {
            let expected_author = bundle.manifest().author.clone();
            let expected_hash = bundle.manifest().content_hash.clone();
            let encoded = bundle.to_bytes();
            let decoded_res = read_verification(&encoded);
            prop_assert!(decoded_res.is_ok());
            if let Ok(signed) = decoded_res {
                prop_assert_eq!(signed.verification, verification);
                prop_assert_eq!(signed.verifier, expected_author);
                prop_assert_eq!(signed.content_hash, expected_hash);
            }
        }
    }

    #[test]
    fn verification_parse_and_publish_reject_malformed_fields(
        base in arb_valid_verification(),
        bad_version in 2u32..=100,
        key_seed in any::<[u8; 32]>(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);

        // Wrong profile version
        let mut wrong_ver = base.clone();
        wrong_ver.profile_version = bad_version;
        if let Ok(bytes) = wrong_ver.to_bytes() {
            prop_assert!(matches!(
                ShellVerification::parse(&bytes),
                Err(ListingError::Malformed(_))
            ));
        }
        prop_assert!(matches!(
            publish_verification(&wrong_ver, 1, &key),
            Err(ListingError::Malformed(_))
        ));

        // Unknown outcome
        let mut bad_outcome = base.clone();
        bad_outcome.outcome = "failed".to_owned();
        if let Ok(bytes) = bad_outcome.to_bytes() {
            prop_assert!(matches!(
                ShellVerification::parse(&bytes),
                Err(ListingError::Malformed(_))
            ));
        }

        // Blank artifact name
        let mut blank_name = base.clone();
        blank_name.artifact.name = "   ".to_owned();
        if let Ok(bytes) = blank_name.to_bytes() {
            prop_assert!(matches!(
                ShellVerification::parse(&bytes),
                Err(ListingError::Malformed(_))
            ));
        }

        // Non-blake3 report digest
        let mut bad_digest = base;
        bad_digest.report = "sha256:0123456789abcdef".to_owned();
        if let Ok(bytes) = bad_digest.to_bytes() {
            prop_assert!(matches!(
                ShellVerification::parse(&bytes),
                Err(ListingError::Malformed(_))
            ));
        }
    }

    #[test]
    fn read_verification_rejects_non_verification_program_bundles(
        payload in proptest::collection::vec(any::<u8>(), 1..=64),
        version in 1u32..=1000,
        key_seed in any::<[u8; 32]>(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let bundle_res = export(
            payload,
            ProgramSpec {
                name: "regular-program",
                version: u64::from(version),
                licence: None,
                description: None,
                categories: &[],
                http_fetch_sources: &[],
                level: None,
            },
            &key,
        );
        prop_assert!(bundle_res.is_ok());
        if let Ok(bundle) = bundle_res {
            let encoded = bundle.to_bytes();
            prop_assert!(matches!(
                read_verification(&encoded),
                Err(ListingError::NotAVerification)
            ));
        }
    }
}
