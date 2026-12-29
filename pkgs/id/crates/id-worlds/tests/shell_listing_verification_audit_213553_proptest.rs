//! Property-based audit tests for `id_worlds::shell_listing` verification
//! (`ShellVerification`, `SignedVerification`, `publish_verification`,
//! `read_verification`).
//!
//! Covers strict JSON parsing, duplicate-key and unknown-field rejection,
//! `blake3:<64 lowercase hex>` digest enforcement, profile/version/outcome
//! guards, and Ed25519 bundle publish/read roundtrips with tamper rejection
//! (Refs #20785).

use ed25519_dalek::SigningKey;
use id_worlds::shell_listing::{
    ListingArtifact, ListingContractPin, REPRODUCED_OUTCOME, SHELL_VERIFICATION_PROFILE,
    SHELL_VERIFICATION_PROFILE_VERSION, ShellVerification, publish_verification,
    read_verification,
};
use proptest::prelude::*;

fn arb_blake3_digest() -> impl Strategy<Value = String> {
    "[0-9a-f]{64}".prop_map(|hex| format!("blake3:{hex}"))
}

fn arb_non_empty_label() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._-]{1,24}"
}

fn arb_valid_verification() -> impl Strategy<Value = ShellVerification> {
    (
        arb_non_empty_label(),
        arb_non_empty_label(),
        arb_blake3_digest(),
        1u32..100,
        0u32..100,
        arb_blake3_digest(),
        arb_blake3_digest(),
    )
        .prop_map(
            |(name, version, art_digest, contract_ver, contract_rev, contract_digest, report)| {
                ShellVerification {
                    profile: SHELL_VERIFICATION_PROFILE.to_owned(),
                    profile_version: SHELL_VERIFICATION_PROFILE_VERSION,
                    artifact: ListingArtifact {
                        name,
                        version,
                        digest: art_digest,
                    },
                    contract: ListingContractPin {
                        version: contract_ver,
                        revision: contract_rev,
                        digest: contract_digest,
                    },
                    report,
                    outcome: REPRODUCED_OUTCOME.to_owned(),
                }
            },
        )
}

proptest! {
    #[test]
    fn valid_verification_roundtrips_bytes_and_signed_bundle(
        verification in arb_valid_verification(),
        seed in any::<[u8; 32]>(),
        bundle_version in 1u64..1_000,
    ) {
        let bytes = verification.to_bytes();
        prop_assert!(bytes.is_ok());
        if let Ok(raw) = bytes {
            let parsed = ShellVerification::parse(&raw);
            prop_assert_eq!(parsed.ok(), Some(verification.clone()));
        }

        let signing_key = SigningKey::from_bytes(&seed);
        let published = publish_verification(&verification, bundle_version, &signing_key);
        prop_assert!(published.is_ok());

        if let Ok(bundle) = published {
            let encoded = bundle.to_bytes();
            let signed = read_verification(&encoded);
            prop_assert!(signed.is_ok());
            if let Ok(sv) = signed {
                prop_assert_eq!(sv.verification, verification);
                prop_assert!(!sv.verifier.is_empty());
                prop_assert!(!sv.content_hash.is_empty());
            }

            // Flipping a byte in the encoded bundle must fail verification.
            if !encoded.is_empty() {
                let mut tampered = encoded;
                let mid = tampered.len() / 2;
                tampered[mid] ^= 0x01;
                prop_assert!(read_verification(&tampered).is_err());
            }
        }
    }

    #[test]
    fn verification_rejects_wrong_profile_version_or_outcome(
        mut verification in arb_valid_verification(),
        bad_str in "[a-z_-]{1,16}",
        bad_ver in 2u32..100,
    ) {
        prop_assume!(bad_str != SHELL_VERIFICATION_PROFILE);
        prop_assume!(bad_str != REPRODUCED_OUTCOME);

        let mut wrong_profile = verification.clone();
        wrong_profile.profile = bad_str.clone();
        if let Ok(bytes) = wrong_profile.to_bytes() {
            prop_assert!(ShellVerification::parse(&bytes).is_err());
        }

        let mut wrong_version = verification.clone();
        wrong_version.profile_version = bad_ver;
        if let Ok(bytes) = wrong_version.to_bytes() {
            prop_assert!(ShellVerification::parse(&bytes).is_err());
        }

        verification.outcome = bad_str;
        if let Ok(bytes) = verification.to_bytes() {
            prop_assert!(ShellVerification::parse(&bytes).is_err());
        }
    }

    #[test]
    fn verification_rejects_blank_artifact_or_malformed_digests(
        verification in arb_valid_verification(),
        spaces in " {0,5}",
        bad_digest in prop_oneof![
            Just("sha256:0000000000000000000000000000000000000000000000000000000000000000".to_owned()),
            "[0-9a-f]{1,63}".prop_map(|h| format!("blake3:{h}")),
            "[A-F]{64}".prop_map(|h| format!("blake3:{h}")),
        ],
    ) {
        let mut blank_name = verification.clone();
        blank_name.artifact.name = spaces.clone();
        if let Ok(bytes) = blank_name.to_bytes() {
            prop_assert!(ShellVerification::parse(&bytes).is_err());
        }

        let mut blank_ver = verification.clone();
        blank_ver.artifact.version = spaces;
        if let Ok(bytes) = blank_ver.to_bytes() {
            prop_assert!(ShellVerification::parse(&bytes).is_err());
        }

        let mut bad_art = verification.clone();
        bad_art.artifact.digest = bad_digest.clone();
        if let Ok(bytes) = bad_art.to_bytes() {
            prop_assert!(ShellVerification::parse(&bytes).is_err());
        }

        let mut bad_contract = verification.clone();
        bad_contract.contract.digest = bad_digest.clone();
        if let Ok(bytes) = bad_contract.to_bytes() {
            prop_assert!(ShellVerification::parse(&bytes).is_err());
        }

        let mut bad_report = verification;
        bad_report.report = bad_digest;
        if let Ok(bytes) = bad_report.to_bytes() {
            prop_assert!(ShellVerification::parse(&bytes).is_err());
        }
    }

    #[test]
    fn verification_rejects_unknown_fields_and_duplicate_keys(
        verification in arb_valid_verification(),
        extra_key in "[a-z]{4,10}",
    ) {
        prop_assume!(
            !matches!(
                extra_key.as_str(),
                "profile" | "profile_version" | "artifact" | "contract" | "report" | "outcome"
            )
        );
        if let Ok(raw) = verification.to_bytes() {
            let text = String::from_utf8_lossy(&raw);
            if let Some(pos) = text.rfind('}') {
                let with_extra = format!("{}, \"{}\": 1 }}", &text[..pos], extra_key);
                prop_assert!(ShellVerification::parse(with_extra.as_bytes()).is_err());

                let with_dup = format!(
                    "{}, \"outcome\": \"{}\" }}",
                    &text[..pos],
                    REPRODUCED_OUTCOME
                );
                prop_assert!(ShellVerification::parse(with_dup.as_bytes()).is_err());
            }
        }
    }
}
