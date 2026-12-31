//! Audit property-based and boundary tests for `id_worlds::shell_listing` (Refs #20785).

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramSpec, export};
use id_worlds::shell_contract::ShellContract;
use id_worlds::shell_listing::{
    CONFORMANCE_REPORT_EVIDENCE, Compatibility, EvidenceBasis, EvidenceStanding, Freshness,
    InspectContext, ListingArtifact, ListingContractPin, ListingError, ListingEvidence,
    ListingSource, ListingStatement, PublisherStanding, RegistryObservation, SHELL_LISTING_PROFILE,
    SHELL_LISTING_PROFILE_VERSION, ShellListing, blake3_digest, contract_digest, inspect,
    publish_listing, read_listing,
};
use proptest::prelude::*;

fn build_statement() -> ListingStatement {
    let mut sends = BTreeSet::new();
    sends.insert(String::from("join"));
    let mut presents = BTreeSet::new();
    presents.insert(String::from("joined"));
    ListingStatement {
        sends,
        presents,
        providers: Vec::new(),
        workflow: vec![String::from("join")],
    }
}

fn build_report_bytes(
    contract: &ShellContract,
    listing: &ShellListing,
    passed: bool,
) -> Result<Vec<u8>, String> {
    let hex_digest = listing
        .contract
        .digest
        .strip_prefix("blake3:")
        .ok_or_else(|| String::from("contract digest missing blake3 prefix"))?;
    let target = listing
        .targets
        .first()
        .ok_or_else(|| String::from("listing missing target"))?;
    let statement_val = serde_json::to_value(&listing.statement)
        .map_err(|err| format!("statement serialize failed: {err}"))?;
    let report = serde_json::json!({
        "schema": "id-shell-conformance-report",
        "schema_version": 1,
        "profile": "strict-public/v1",
        "passed": passed,
        "contract": {
            "version": contract.version,
            "revision": contract.revision,
            "digest": {
                "algorithm": "blake3",
                "value": hex_digest,
            },
        },
        "checks": [
            {
                "artifact": {
                    "name": listing.artifact.name,
                    "version": listing.artifact.version,
                    "digest": listing.artifact.digest,
                },
                "target": target,
                "checks": [
                    { "outcome": "pass" }
                ],
                "statement": statement_val,
            }
        ],
    });
    serde_json::to_vec(&report).map_err(|err| format!("report serialize failed: {err}"))
}

fn build_listing(
    contract: &ShellContract,
    name: String,
    version: String,
    location: String,
    license: String,
    targets: Vec<String>,
    artifact_digest: String,
    evidence_digest: String,
    requires: Vec<String>,
) -> ShellListing {
    ShellListing {
        profile: String::from(SHELL_LISTING_PROFILE),
        profile_version: SHELL_LISTING_PROFILE_VERSION,
        requires,
        artifact: ListingArtifact {
            name,
            version,
            digest: artifact_digest,
        },
        source: ListingSource { location, license },
        targets,
        contract: ListingContractPin {
            version: contract.version,
            revision: contract.revision,
            digest: contract_digest(),
        },
        statement: build_statement(),
        exclusions: Vec::new(),
        evidence: vec![ListingEvidence {
            kind: String::from(CONFORMANCE_REPORT_EVIDENCE),
            digest: evidence_digest,
        }],
        extensions: BTreeMap::new(),
    }
}

proptest! {
    #[test]
    fn shell_listing_parse_and_publish_read_roundtrip(
        artifact_name in "[a-z0-9][a-z0-9_-]{0,15}",
        artifact_version in "[0-9]{1,2}\\.[0-9]{1,2}\\.[0-9]{1,2}",
        location in "https://example\\.invalid/[a-z0-9_-]{1,12}",
        license in "MIT|Apache-2\\.0|BSD-3-Clause",
        targets in prop::collection::vec("[a-z0-9_-]{3,20}", 1..=4),
        bundle_version in 1u64..=1_000,
        key_seed in any::<[u8; 32]>(),
        artifact_bytes in prop::collection::vec(any::<u8>(), 0..=64),
        report_bytes in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let contract = ShellContract::embedded()
            .map_err(|err| TestCaseError::fail(format!("embedded contract failed: {err}")))?;
        let listing = build_listing(
            contract,
            artifact_name.clone(),
            artifact_version,
            location,
            license,
            targets,
            blake3_digest(&artifact_bytes),
            blake3_digest(&report_bytes),
            Vec::new(),
        );

        let canonical = listing
            .to_bytes()
            .map_err(|err| TestCaseError::fail(format!("to_bytes failed: {err}")))?;
        let parsed = ShellListing::parse(&canonical)
            .map_err(|err| TestCaseError::fail(format!("parse failed: {err}")))?;
        prop_assert_eq!(&parsed, &listing);

        let signer = SigningKey::from_bytes(&key_seed);
        let bundle = publish_listing(&listing, bundle_version, &signer)
            .map_err(|err| TestCaseError::fail(format!("publish_listing failed: {err}")))?;
        let signed = read_listing(&bundle.to_bytes())
            .map_err(|err| TestCaseError::fail(format!("read_listing failed: {err}")))?;

        prop_assert_eq!(&signed.listing, &listing);
        prop_assert_eq!(signed.version, bundle_version);
        prop_assert_eq!(&signed.name, &format!("shell-listing:{artifact_name}"));
        prop_assert_eq!(signed.publisher.len(), 64);
        prop_assert!(signed.publisher.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
    }

    #[test]
    fn inspect_freshness_standing_and_current_compatibility_gate(
        now in 0u64..=1_000_000,
        observed_at in 0u64..=1_000_000,
        max_age_secs in 0u64..=50_000,
        listed in any::<bool>(),
        has_observation in any::<bool>(),
        trusted_pub in any::<bool>(),
        has_unknown_require in any::<bool>(),
        report_passed in any::<bool>(),
        key_seed in any::<[u8; 32]>(),
    ) {
        let contract = ShellContract::embedded()
            .map_err(|err| TestCaseError::fail(format!("embedded contract failed: {err}")))?;
        let requires = if has_unknown_require {
            vec![String::from("unknown-profile-v99")]
        } else {
            Vec::new()
        };

        let mut listing = build_listing(
            contract,
            String::from("demo-shell"),
            String::from("1.0.0"),
            String::from("https://example.invalid/demo-shell"),
            String::from("MIT"),
            vec![String::from("x86_64-unknown-linux-gnu")],
            blake3_digest(b"demo-artifact"),
            blake3_digest(b"placeholder"),
            requires,
        );

        let report_bytes = build_report_bytes(contract, &listing, report_passed)
            .map_err(TestCaseError::fail)?;
        listing.evidence[0].digest = blake3_digest(&report_bytes);

        let signer = SigningKey::from_bytes(&key_seed);
        let bundle = publish_listing(&listing, 1, &signer)
            .map_err(|err| TestCaseError::fail(format!("publish failed: {err}")))?;
        let signed = read_listing(&bundle.to_bytes())
            .map_err(|err| TestCaseError::fail(format!("read failed: {err}")))?;

        let mut trusted_publishers = BTreeSet::new();
        if trusted_pub {
            trusted_publishers.insert(signed.publisher.clone());
        }
        let trusted_verifiers = BTreeSet::new();
        let reports = vec![report_bytes];
        let observation = has_observation.then(|| RegistryObservation {
            registry: String::from("registry-a"),
            observed_at,
            listed,
        });

        let ctx = InspectContext {
            contract,
            trusted_publishers: &trusted_publishers,
            reports: &reports,
            trusted_verifiers: &trusted_verifiers,
            verifications: &[],
            observation,
            now,
            max_age_secs,
        };
        let result = inspect(&signed, &ctx);

        let expected_standing = if trusted_pub {
            PublisherStanding::Trusted
        } else {
            PublisherStanding::Unknown
        };
        prop_assert_eq!(result.standing, expected_standing);

        let is_fresh = has_observation && now.saturating_sub(observed_at) <= max_age_secs;
        if !has_observation {
            prop_assert_eq!(result.freshness, Freshness::Unobserved);
            prop_assert_eq!(result.listed, None);
        } else if is_fresh {
            prop_assert_eq!(result.freshness, Freshness::Fresh { observed_at });
            prop_assert_eq!(result.listed, Some(listed));
        } else {
            prop_assert_eq!(result.freshness, Freshness::Stale { observed_at });
            prop_assert_eq!(result.listed, Some(listed));
        }

        // By reference: Compatibility (shell_listing.rs:386) and
        // EvidenceStanding (shell_listing.rs:407) are Clone, not Copy,
        // and result is borrowed again by
        // shows_current_compatibility() below.
        if has_unknown_require {
            prop_assert!(matches!(&result.compatibility, Compatibility::Incompatible(_)));
        } else {
            prop_assert_eq!(&result.compatibility, &Compatibility::Matches);
        }

        if report_passed {
            prop_assert_eq!(
                &result.evidence,
                &EvidenceStanding::Passed(EvidenceBasis::SelfReported)
            );
        } else {
            prop_assert!(matches!(&result.evidence, EvidenceStanding::Mismatch(_)));
        }

        let expected_compat =
            trusted_pub && !has_unknown_require && report_passed && is_fresh && listed;
        prop_assert_eq!(result.shows_current_compatibility(), expected_compat);
    }

    #[test]
    fn listing_check_rejects_malformed_digests_and_profile_fields(
        bad_hex in "[A-F0-9]{1,63}|[g-z]{64}",
        bad_version in 2u32..100,
    ) {
        let contract = ShellContract::embedded()
            .map_err(|err| TestCaseError::fail(format!("embedded contract failed: {err}")))?;
        let base = build_listing(
            contract,
            String::from("bad-shell"),
            String::from("0.1.0"),
            String::from("https://example.invalid/bad"),
            String::from("MIT"),
            vec![String::from("aarch64-unknown-linux-gnu")],
            blake3_digest(b"art"),
            blake3_digest(b"rep"),
            Vec::new(),
        );

        let mut bad_art = base.clone();
        bad_art.artifact.digest = format!("blake3:{bad_hex}");
        let bad_art_bytes = bad_art
            .to_bytes()
            .map_err(|err| TestCaseError::fail(format!("to_bytes: {err}")))?;
        prop_assert!(matches!(
            ShellListing::parse(&bad_art_bytes),
            Err(ListingError::Malformed(_))
        ));

        let mut bad_ver = base.clone();
        bad_ver.profile_version = bad_version;
        let bad_ver_bytes = bad_ver
            .to_bytes()
            .map_err(|err| TestCaseError::fail(format!("to_bytes: {err}")))?;
        prop_assert!(matches!(
            ShellListing::parse(&bad_ver_bytes),
            Err(ListingError::Malformed(_))
        ));

        let mut empty_targets = base;
        empty_targets.targets.clear();
        let empty_targets_bytes = empty_targets
            .to_bytes()
            .map_err(|err| TestCaseError::fail(format!("to_bytes: {err}")))?;
        prop_assert!(matches!(
            ShellListing::parse(&empty_targets_bytes),
            Err(ListingError::Malformed(_))
        ));
    }

    #[test]
    fn blake3_digest_format_and_determinism(
        a in prop::collection::vec(any::<u8>(), 0..=128),
        b in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        let da = blake3_digest(&a);
        let da_again = blake3_digest(&a);
        let db = blake3_digest(&b);

        prop_assert_eq!(&da, &da_again);
        prop_assert_eq!(da.len(), 71);
        let hex = da.strip_prefix("blake3:");
        prop_assert!(hex.is_some());
        if let Some(hex) = hex {
            prop_assert_eq!(hex.len(), 64);
            prop_assert!(hex.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)));
        }
        if a != b {
            prop_assert_ne!(da, db);
        }
    }
}

#[test]
fn parse_rejects_duplicate_keys_unknown_fields_and_non_listing_bundles() {
    let dup_json = br#"{"profile":"id-shell-listing","profile":"id-shell-listing"}"#;
    assert!(matches!(
        ShellListing::parse(dup_json),
        Err(ListingError::Malformed(_))
    ));

    let unknown_field_json =
        br#"{"profile":"id-shell-listing","profile_version":1,"unknown":true}"#;
    assert!(matches!(
        ShellListing::parse(unknown_field_json),
        Err(ListingError::Malformed(_))
    ));

    let signer = SigningKey::from_bytes(&[7u8; 32]);
    let non_listing = export(
        b"plain-program-payload".to_vec(),
        ProgramSpec {
            name: "not-a-shell",
            version: 1,
            licence: Some("MIT"),
            description: Some("non-listing test bundle"),
            categories: &["utility"],
            http_fetch_sources: &[],
            level: None,
        },
        &signer,
    );
    assert!(non_listing.is_ok());
    if let Ok(bundle) = non_listing {
        assert!(matches!(
            read_listing(&bundle.to_bytes()),
            Err(ListingError::NotAListing)
        ));
    }
}

#[test]
fn inspect_missing_and_corrupt_reports_fail_closed() {
    let embedded = ShellContract::embedded();
    assert!(embedded.is_ok());
    if let Ok(contract) = embedded {
        let corrupt_report = b"not-valid-json".to_vec();
        let listing = build_listing(
            contract,
            String::from("corrupt-shell"),
            String::from("1.0.0"),
            String::from("https://example.invalid/corrupt"),
            String::from("MIT"),
            vec![String::from("x86_64-unknown-linux-gnu")],
            blake3_digest(b"art"),
            blake3_digest(&corrupt_report),
            Vec::new(),
        );
        let signer = SigningKey::from_bytes(&[9u8; 32]);
        let published = publish_listing(&listing, 1, &signer);
        assert!(published.is_ok());
        if let Ok(bundle) = published {
            let read = read_listing(&bundle.to_bytes());
            assert!(read.is_ok());
            if let Ok(signed) = read {
                let mut trusted = BTreeSet::new();
                trusted.insert(signed.publisher.clone());
                let verifiers = BTreeSet::new();

                let missing_ctx = InspectContext {
                    contract,
                    trusted_publishers: &trusted,
                    reports: &[],
                    trusted_verifiers: &verifiers,
                    verifications: &[],
                    observation: Some(RegistryObservation {
                        registry: String::from("reg"),
                        observed_at: 100,
                        listed: true,
                    }),
                    now: 100,
                    max_age_secs: 60,
                };
                let missing_res = inspect(&signed, &missing_ctx);
                assert!(matches!(
                    &missing_res.evidence,
                    EvidenceStanding::Missing(_)
                ));
                assert!(!missing_res.shows_current_compatibility());

                let corrupt_reports = vec![corrupt_report];
                let corrupt_ctx = InspectContext {
                    contract,
                    trusted_publishers: &trusted,
                    reports: &corrupt_reports,
                    trusted_verifiers: &verifiers,
                    verifications: &[],
                    observation: Some(RegistryObservation {
                        registry: String::from("reg"),
                        observed_at: 100,
                        listed: true,
                    }),
                    now: 100,
                    max_age_secs: 60,
                };
                let corrupt_res = inspect(&signed, &corrupt_ctx);
                assert!(matches!(
                    &corrupt_res.evidence,
                    EvidenceStanding::Corrupt(_)
                ));
                assert!(!corrupt_res.shows_current_compatibility());
            }
        }
    }
}
