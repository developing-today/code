//! Property-based tests for `id_worlds::shell_listing` verification profile
//! parsing, digest validation, duplicate-key / unknown-field rejection, and
//! Ed25519 signed bundle publish/read round-trips (Refs #20785).

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramSpec, export};
use id_worlds::shell_listing::{
    ListingArtifact, ListingContractPin, ListingError, REPRODUCED_OUTCOME,
    SHELL_VERIFICATION_PROFILE, SHELL_VERIFICATION_PROFILE_VERSION, ShellVerification,
    blake3_digest, publish_verification, read_verification,
};
use proptest::prelude::*;

fn arb_valid_verification() -> impl Strategy<Value = ShellVerification> {
    (
        "[a-z0-9_-]{1,16}",
        "[0-9]{1,2}\\.[0-9]{1,2}\\.[0-9]{1,2}",
        prop::collection::vec(any::<u8>(), 0..32),
        any::<u32>(),
        any::<u32>(),
        prop::collection::vec(any::<u8>(), 0..32),
        prop::collection::vec(any::<u8>(), 0..32),
    )
        .prop_map(
            |(name, version, art_bytes, c_ver, c_rev, c_bytes, rep_bytes)| ShellVerification {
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
                report: blake3_digest(&rep_bytes),
                outcome: REPRODUCED_OUTCOME.to_owned(),
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Valid `ShellVerification` documents round-trip losslessly through
    /// `to_bytes()` -> `parse()`, and `parse()` rejects both unknown fields and
    /// duplicate JSON keys.
    #[test]
    fn prop_shell_verification_parse_roundtrip_and_strict_json(
        verification in arb_valid_verification(),
        extra_key in "[a-z]{3,10}",
    ) {
        let bytes_res = verification.to_bytes();
        prop_assert!(bytes_res.is_ok());
        if let Ok(bytes) = bytes_res {
            let parsed = ShellVerification::parse(&bytes);
            prop_assert!(parsed.is_ok());
            if let Ok(roundtripped) = parsed {
                prop_assert_eq!(roundtripped, verification.clone());
            }

            // Inject an unknown top-level field -> must fail.
            let val_res: Result<serde_json::Value, _> = serde_json::from_slice(&bytes);
            prop_assert!(val_res.is_ok());
            if let Ok(mut val) = val_res
                && let Some(obj) = val.as_object_mut()
            {
                obj.insert(format!("extra_{extra_key}"), serde_json::Value::Bool(true));
                let extra_bytes = serde_json::to_vec(&val);
                prop_assert!(extra_bytes.is_ok());
                if let Ok(raw) = extra_bytes {
                    prop_assert!(ShellVerification::parse(&raw).is_err());
                }
            }

            // Inject a duplicate top-level key -> must fail.
            let text_res = String::from_utf8(bytes);
            prop_assert!(text_res.is_ok());
            if let Ok(text) = text_res
                && let Some(trimmed) = text.trim_end().strip_suffix('}')
            {
                let dup = format!("{trimmed}, \"outcome\": \"{REPRODUCED_OUTCOME}\"}}");
                prop_assert!(ShellVerification::parse(dup.as_bytes()).is_err());
            }
        }
    }

    /// `ShellVerification::parse` rejects any mismatch in `profile`,
    /// `profile_version`, `outcome`, or empty/whitespace artifact identity.
    #[test]
    fn prop_shell_verification_rejects_profile_outcome_and_identity_drift(
        base in arb_valid_verification(),
        bad_profile in "[a-z]{3,12}",
        bad_version in 2u32..1000u32,
        bad_outcome in "[a-z]{3,12}",
    ) {
        if bad_profile != SHELL_VERIFICATION_PROFILE {
            let mut v = base.clone();
            v.profile = bad_profile;
            if let Ok(bytes) = v.to_bytes() {
                prop_assert!(ShellVerification::parse(&bytes).is_err());
            }
        }

        let mut v_ver = base.clone();
        v_ver.profile_version = bad_version;
        if let Ok(bytes) = v_ver.to_bytes() {
            prop_assert!(ShellVerification::parse(&bytes).is_err());
        }

        if bad_outcome != REPRODUCED_OUTCOME {
            let mut v_out = base.clone();
            v_out.outcome = bad_outcome;
            if let Ok(bytes) = v_out.to_bytes() {
                prop_assert!(ShellVerification::parse(&bytes).is_err());
            }
        }

        let mut v_empty_name = base.clone();
        v_empty_name.artifact.name = "   ".to_owned();
        if let Ok(bytes) = v_empty_name.to_bytes() {
            prop_assert!(ShellVerification::parse(&bytes).is_err());
        }

        let mut v_empty_ver = base;
        v_empty_ver.artifact.version = "\t".to_owned();
        if let Ok(bytes) = v_empty_ver.to_bytes() {
            prop_assert!(ShellVerification::parse(&bytes).is_err());
        }
    }

    /// `ShellVerification::parse` rejects malformed digests (uppercase hex,
    /// wrong length, or missing `blake3:` prefix) in artifact, contract, or report.
    #[test]
    fn prop_shell_verification_rejects_malformed_digests(
        base in arb_valid_verification(),
        bad_hex in "[A-F0-9]{1,32}",
    ) {
        let mut v_art = base.clone();
        v_art.artifact.digest = format!("blake3:{bad_hex}");
        if let Ok(bytes) = v_art.to_bytes() {
            prop_assert!(ShellVerification::parse(&bytes).is_err());
        }

        let mut v_contract = base.clone();
        v_contract.contract.digest = v_contract.contract.digest.to_ascii_uppercase();
        if let Ok(bytes) = v_contract.to_bytes() {
            prop_assert!(ShellVerification::parse(&bytes).is_err());
        }

        let mut v_report = base;
        v_report.report = v_report
            .report
            .strip_prefix("blake3:")
            .unwrap_or("deadbeef")
            .to_owned();
        if let Ok(bytes) = v_report.to_bytes() {
            prop_assert!(ShellVerification::parse(&bytes).is_err());
        }
    }

    /// `publish_verification` and `read_verification` round-trip a signed
    /// verification bundle offline and reject single-byte payload tampering.
    #[test]
    fn prop_publish_and_read_verification_roundtrip_and_tamper_rejection(
        verification in arb_valid_verification(),
        bundle_version in 1u64..10_000u64,
        key_bytes in any::<[u8; 32]>(),
        flip_offset in 0usize..256usize,
    ) {
        let signing_key = SigningKey::from_bytes(&key_bytes);
        let published = publish_verification(&verification, bundle_version, &signing_key);
        prop_assert!(published.is_ok());

        if let Ok(bundle) = published {
            let encoded = bundle.to_bytes();
            let read_back = read_verification(&encoded);
            prop_assert!(read_back.is_ok());
            if let Ok(signed) = read_back {
                prop_assert_eq!(signed.verification, verification);
                prop_assert!(!signed.verifier.is_empty());
                prop_assert!(!signed.content_hash.is_empty());
            }

            if !encoded.is_empty() {
                let mut tampered = encoded;
                let idx = flip_offset % tampered.len();
                tampered[idx] ^= 0x01;
                prop_assert!(read_verification(&tampered).is_err());
            }
        }
    }

    /// `read_verification` refuses a valid signed `ProgramBundle` that does not
    /// carry `SHELL_VERIFICATION_CATEGORY` with `ListingError::NotAVerification`.
    #[test]
    fn prop_read_verification_rejects_non_verification_bundle(
        payload in prop::collection::vec(any::<u8>(), 1..64),
        key_bytes in any::<[u8; 32]>(),
    ) {
        let signing_key = SigningKey::from_bytes(&key_bytes);
        let bundle = export(
            payload,
            ProgramSpec {
                name: "ordinary-program",
                version: 1,
                licence: None,
                description: None,
                categories: &["utility"],
                http_fetch_sources: &[],
                level: None,
            },
            &signing_key,
        );
        prop_assert!(bundle.is_ok());
        if let Ok(b) = bundle {
            let res = read_verification(&b.to_bytes());
            prop_assert!(matches!(res, Err(ListingError::NotAVerification)));
        }
    }
}
