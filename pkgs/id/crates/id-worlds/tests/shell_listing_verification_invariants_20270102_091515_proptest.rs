//! Property-based integration invariants for `id_worlds::shell_listing::verification`.
//!
//! Verifies `ShellVerification` strict parsing (profile, version, outcome,
//! non-blank artifact metadata, lowercase `blake3:` digests, unknown-field and
//! duplicate-key rejection), signed `publish_verification` / `read_verification`
//! bundle round-trips, and category gating (`NotAVerification`).

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramSpec, export};
use id_worlds::shell_listing::verification::{
    REPRODUCED_OUTCOME, SHELL_VERIFICATION_PROFILE, SHELL_VERIFICATION_PROFILE_VERSION,
    ShellVerification, publish_verification, read_verification,
};
use id_worlds::shell_listing::{ListingArtifact, ListingContractPin, ListingError};
use proptest::prelude::*;

fn hex_of(bytes: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn arb_blake3_digest() -> impl Strategy<Value = String> {
    any::<[u8; 32]>().prop_map(|bytes| format!("blake3:{}", hex_of(&bytes)))
}

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{0,15}"
}

fn arb_valid_verification() -> impl Strategy<Value = ShellVerification> {
    (
        arb_ident(),
        arb_ident(),
        arb_blake3_digest(),
        1u32..=10u32,
        0u32..=100u32,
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
    fn prop_verification_roundtrip_and_strict_field_validation(
        v in arb_valid_verification(),
        bad_profile in "[a-z]{3,12}",
        bad_outcome in "[a-z]{3,12}",
    ) {
        prop_assume!(bad_profile != SHELL_VERIFICATION_PROFILE);
        prop_assume!(bad_outcome != REPRODUCED_OUTCOME);

        let Ok(bytes) = v.to_bytes() else {
            return Err(TestCaseError::fail("to_bytes failed on valid verification"));
        };
        let Ok(parsed) = ShellVerification::parse(&bytes) else {
            return Err(TestCaseError::fail("parse failed on valid verification"));
        };
        prop_assert_eq!(&parsed, &v);

        let mut wrong_profile = v.clone();
        wrong_profile.profile = bad_profile;
        if let Ok(raw) = wrong_profile.to_bytes() {
            prop_assert!(matches!(ShellVerification::parse(&raw), Err(ListingError::Malformed(_))));
        }

        let mut wrong_version = v.clone();
        wrong_version.profile_version = SHELL_VERIFICATION_PROFILE_VERSION.wrapping_add(1);
        if let Ok(raw) = wrong_version.to_bytes() {
            prop_assert!(matches!(ShellVerification::parse(&raw), Err(ListingError::Malformed(_))));
        }

        let mut wrong_outcome = v.clone();
        wrong_outcome.outcome = bad_outcome;
        if let Ok(raw) = wrong_outcome.to_bytes() {
            prop_assert!(matches!(ShellVerification::parse(&raw), Err(ListingError::Malformed(_))));
        }

        let mut blank_version = v.clone();
        blank_version.artifact.version = " \t ".to_owned();
        if let Ok(raw) = blank_version.to_bytes() {
            prop_assert!(matches!(ShellVerification::parse(&raw), Err(ListingError::Malformed(_))));
        }

        let mut upper_digest = v.clone();
        upper_digest.report = format!("blake3:{}", "A".repeat(64));
        if let Ok(raw) = upper_digest.to_bytes() {
            prop_assert!(matches!(ShellVerification::parse(&raw), Err(ListingError::Malformed(_))));
        }
    }

    #[test]
    fn prop_verification_rejects_unknown_and_duplicate_json_keys(
        v in arb_valid_verification(),
        extra_key in "[a-z]{4,10}",
    ) {
        prop_assume!(
            extra_key != "profile"
                && extra_key != "profile_version"
                && extra_key != "artifact"
                && extra_key != "contract"
                && extra_key != "report"
                && extra_key != "outcome"
        );
        let Ok(bytes) = v.to_bytes() else {
            return Err(TestCaseError::fail("to_bytes failed"));
        };
        let Ok(mut val) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
            return Err(TestCaseError::fail("serde_json::from_slice failed"));
        };
        if let Some(map) = val.as_object_mut() {
            map.insert(extra_key, serde_json::Value::Bool(true));
        }
        if let Ok(with_extra) = serde_json::to_vec(&val) {
            prop_assert!(matches!(
                ShellVerification::parse(&with_extra),
                Err(ListingError::Malformed(_))
            ));
        }

        let dup_json = format!(
            "{{\"profile\":\"{SHELL_VERIFICATION_PROFILE}\",\"profile\":\"{SHELL_VERIFICATION_PROFILE}\",\"profile_version\":{SHELL_VERIFICATION_PROFILE_VERSION},\"artifact\":{{\"name\":\"{}\",\"version\":\"{}\",\"digest\":\"{}\"}},\"contract\":{{\"version\":{},\"revision\":{},\"digest\":\"{}\"}},\"report\":\"{}\",\"outcome\":\"{REPRODUCED_OUTCOME}\"}}",
            v.artifact.name,
            v.artifact.version,
            v.artifact.digest,
            v.contract.version,
            v.contract.revision,
            v.contract.digest,
            v.report,
        );
        prop_assert!(matches!(
            ShellVerification::parse(dup_json.as_bytes()),
            Err(ListingError::Malformed(_))
        ));
    }

    #[test]
    fn prop_publish_and_read_verification_roundtrip_and_tamper_rejection(
        v in arb_valid_verification(),
        version in 1u64..=10_000u64,
        seed in any::<[u8; 32]>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let Ok(bundle) = publish_verification(&v, version, &key) else {
            return Err(TestCaseError::fail("publish_verification failed"));
        };
        let raw = bundle.to_bytes();
        let Ok(signed) = read_verification(&raw) else {
            return Err(TestCaseError::fail("read_verification failed"));
        };
        prop_assert_eq!(signed.verification, v);
        prop_assert_eq!(signed.verifier.len(), 64);
        prop_assert!(!signed.content_hash.is_empty());

        if !raw.is_empty() {
            let mut tampered = raw;
            let last_idx = tampered.len() - 1;
            tampered[last_idx] ^= 0xff;
            prop_assert!(read_verification(&tampered).is_err());
        }
    }

    #[test]
    fn prop_read_verification_rejects_bundle_without_verification_category(
        v in arb_valid_verification(),
        version in 1u64..=1_000u64,
        seed in any::<[u8; 32]>(),
        other_category in "[a-z][a-z0-9-]{3,16}",
    ) {
        prop_assume!(other_category != "id-shell-verification-v1");
        let key = SigningKey::from_bytes(&seed);
        let Ok(payload) = v.to_bytes() else {
            return Err(TestCaseError::fail("to_bytes failed"));
        };
        let Ok(bundle) = export(
            payload,
            ProgramSpec {
                name: "non-verification-bundle",
                version,
                licence: None,
                description: None,
                categories: &[other_category.as_str()],
                http_fetch_sources: &[],
                level: None,
            },
            &key,
        ) else {
            return Err(TestCaseError::fail("export failed"));
        };
        let raw = bundle.to_bytes();
        prop_assert!(matches!(
            read_verification(&raw),
            Err(ListingError::NotAVerification)
        ));
    }
}
