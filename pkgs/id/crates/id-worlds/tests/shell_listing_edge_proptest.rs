//! Edge-case property-based tests for `id_worlds::shell_listing` (Refs #20785).

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_worlds::shell_contract::ShellContract;
use id_worlds::shell_listing::{
    CONFORMANCE_REPORT_EVIDENCE, Compatibility, EvidenceBasis, EvidenceStanding, Freshness,
    InspectContext, ListingArtifact, ListingContractPin, ListingError, ListingEvidence,
    ListingSource, ListingStatement, PublisherStanding, RegistryObservation, SHELL_LISTING_PROFILE,
    SHELL_LISTING_PROFILE_VERSION, ShellListing, ShellVerification, blake3_digest, contract_digest,
    inspect, publish_listing, publish_verification, read_listing, read_verification,
};
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;
use serde_json::{Value, json};

fn non_blank_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{0,15}"
}

fn valid_listing_for_embedded(
    name: String,
    version: String,
    art_bytes: Vec<u8>,
    report_bytes: Vec<u8>,
    target: String,
) -> Result<ShellListing, TestCaseError> {
    let embedded = ShellContract::embedded().map_err(TestCaseError::fail)?;
    Ok(ShellListing {
        profile: SHELL_LISTING_PROFILE.to_owned(),
        profile_version: SHELL_LISTING_PROFILE_VERSION,
        requires: Vec::new(),
        artifact: ListingArtifact {
            name,
            version,
            digest: blake3_digest(&art_bytes),
        },
        source: ListingSource {
            location: "https://example.invalid/shell-src".to_owned(),
            license: "MIT".to_owned(),
        },
        targets: vec![target],
        contract: ListingContractPin {
            version: embedded.version,
            revision: embedded.revision,
            digest: contract_digest(),
        },
        statement: ListingStatement {
            sends: BTreeSet::from(["join".to_owned()]),
            presents: BTreeSet::from(["welcome".to_owned()]),
            providers: Vec::new(),
            workflow: vec!["join".to_owned()],
        },
        exclusions: Vec::new(),
        evidence: vec![ListingEvidence {
            kind: CONFORMANCE_REPORT_EVIDENCE.to_owned(),
            digest: blake3_digest(&report_bytes),
        }],
        extensions: BTreeMap::new(),
    })
}

fn matching_report_bytes(
    listing: &ShellListing,
    passed: bool,
    target: &str,
) -> Result<Vec<u8>, TestCaseError> {
    let digest_hex = listing
        .contract
        .digest
        .strip_prefix("blake3:")
        .ok_or_else(|| TestCaseError::fail("contract digest missing blake3 prefix"))?;
    let report = json!({
        "schema": "id-shell-conformance-report",
        "schema_version": 1,
        "profile": "strict-public/v1",
        "passed": passed,
        "contract": {
            "version": listing.contract.version,
            "revision": listing.contract.revision,
            "digest": {
                "algorithm": "blake3",
                "value": digest_hex
            }
        },
        "checks": [
            {
                "artifact": {
                    "name": listing.artifact.name,
                    "version": listing.artifact.version,
                    "digest": listing.artifact.digest
                },
                "target": target,
                "statement": {
                    "sends": ["join"],
                    "presents": ["welcome"],
                    "providers": [],
                    "workflow": ["join"]
                },
                "checks": [
                    { "outcome": if passed { "pass" } else { "fail" } }
                ]
            }
        ]
    });
    serde_json::to_vec(&report).map_err(|err| TestCaseError::fail(err.to_string()))
}

proptest! {
    #[test]
    fn shell_listing_parse_roundtrip_and_strict_rejection(
        name in non_blank_ident(),
        version in non_blank_ident(),
        target in non_blank_ident(),
        art_bytes in prop::collection::vec(any::<u8>(), 1..=32),
        rep_bytes in prop::collection::vec(any::<u8>(), 1..=32),
    ) {
        let listing = valid_listing_for_embedded(name, version, art_bytes, rep_bytes, target)?;
        let bytes = listing.to_bytes().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let parsed = ShellListing::parse(&bytes).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(&parsed, &listing);

        let mut bad_profile = listing.clone();
        bad_profile.profile = "wrong-profile".to_owned();
        let bad_bytes = bad_profile.to_bytes().map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(matches!(ShellListing::parse(&bad_bytes), Err(ListingError::Malformed(_))));

        let mut bad_ver = listing.clone();
        bad_ver.profile_version = SHELL_LISTING_PROFILE_VERSION.wrapping_add(1);
        let bad_bytes = bad_ver.to_bytes().map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(matches!(ShellListing::parse(&bad_bytes), Err(ListingError::Malformed(_))));

        let mut blank_name = listing.clone();
        blank_name.artifact.name = "   ".to_owned();
        let bad_bytes = blank_name.to_bytes().map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(matches!(ShellListing::parse(&bad_bytes), Err(ListingError::Malformed(_))));

        let mut empty_targets = listing.clone();
        empty_targets.targets.clear();
        let bad_bytes = empty_targets.to_bytes().map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(matches!(ShellListing::parse(&bad_bytes), Err(ListingError::Malformed(_))));

        let mut upper_digest = listing.clone();
        upper_digest.artifact.digest = upper_digest.artifact.digest.to_uppercase();
        let bad_bytes = upper_digest.to_bytes().map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(matches!(ShellListing::parse(&bad_bytes), Err(ListingError::Malformed(_))));

        let mut no_evidence = listing.clone();
        no_evidence.evidence.clear();
        let bad_bytes = no_evidence.to_bytes().map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(matches!(ShellListing::parse(&bad_bytes), Err(ListingError::Malformed(_))));

        let mut bad_kind = listing.clone();
        if let Some(first) = bad_kind.evidence.first_mut() {
            first.kind = "other-report".to_owned();
        }
        let bad_bytes = bad_kind.to_bytes().map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(matches!(ShellListing::parse(&bad_bytes), Err(ListingError::Malformed(_))));

        let mut obj: Value = serde_json::from_slice(&bytes).map_err(|e| TestCaseError::fail(e.to_string()))?;
        if let Some(map) = obj.as_object_mut() {
            map.insert("unknown_field".to_owned(), Value::Bool(true));
        }
        let extra_bytes = serde_json::to_vec(&obj).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(matches!(ShellListing::parse(&extra_bytes), Err(ListingError::Malformed(_))));
    }

    #[test]
    fn publish_and_read_listing_bundle_roundtrip_and_category_gate(
        name in non_blank_ident(),
        version in non_blank_ident(),
        target in non_blank_ident(),
        bundle_ver in 1_u64..=10_000,
        seed in any::<[u8; 32]>(),
        art_bytes in prop::collection::vec(any::<u8>(), 1..=24),
        rep_bytes in prop::collection::vec(any::<u8>(), 1..=24),
    ) {
        let mut listing = valid_listing_for_embedded(name, version, art_bytes, rep_bytes, target.clone())?;
        let report = matching_report_bytes(&listing, true, &target)?;
        listing.evidence = vec![ListingEvidence {
            kind: CONFORMANCE_REPORT_EVIDENCE.to_owned(),
            digest: blake3_digest(&report),
        }];

        let key = SigningKey::from_bytes(&seed);
        let bundle = publish_listing(&listing, bundle_ver, &key)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let raw = bundle.to_bytes();
        let signed = read_listing(&raw).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(&signed.listing, &listing);
        prop_assert_eq!(signed.version, bundle_ver);

        // Cross-category refusal: listing bundle is not a verification bundle.
        prop_assert!(matches!(read_verification(&raw), Err(ListingError::NotAVerification)));

        // Verification bundle is not a listing bundle.
        let verification = ShellVerification::of_report(&listing, &report)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let ver_bundle = publish_verification(&verification, bundle_ver, &key)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(matches!(read_listing(&ver_bundle.to_bytes()), Err(ListingError::NotAListing)));
    }

    #[test]
    fn inspect_freshness_boundary_and_shows_current_compatibility_conjunction(
        name in non_blank_ident(),
        version in non_blank_ident(),
        target in non_blank_ident(),
        observed_at in 0_u64..=1_000_000,
        max_age_secs in 0_u64..=10_000,
        now in 0_u64..=1_020_000,
        listed_flag in any::<bool>(),
        trusted_flag in any::<bool>(),
        seed in any::<[u8; 32]>(),
    ) {
        let embedded = ShellContract::embedded().map_err(TestCaseError::fail)?;
        let mut listing = valid_listing_for_embedded(
            name,
            version,
            b"artifact-bytes".to_vec(),
            b"placeholder".to_vec(),
            target.clone(),
        )?;
        let report = matching_report_bytes(&listing, true, &target)?;
        listing.evidence = vec![ListingEvidence {
            kind: CONFORMANCE_REPORT_EVIDENCE.to_owned(),
            digest: blake3_digest(&report),
        }];
        let key = SigningKey::from_bytes(&seed);
        let bundle = publish_listing(&listing, 1, &key)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let signed = read_listing(&bundle.to_bytes())
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        let mut trusted = BTreeSet::new();
        if trusted_flag {
            trusted.insert(signed.publisher.clone());
        }
        let empty_verifiers = BTreeSet::new();
        let reports = vec![report];
        let ctx = InspectContext {
            contract: embedded,
            trusted_publishers: &trusted,
            reports: &reports,
            trusted_verifiers: &empty_verifiers,
            verifications: &[],
            observation: Some(RegistryObservation {
                registry: "primary".to_owned(),
                observed_at,
                listed: listed_flag,
            }),
            now,
            max_age_secs,
        };
        let result = inspect(&signed, &ctx);
        let expected_fresh = now.saturating_sub(observed_at) <= max_age_secs;
        if expected_fresh {
            prop_assert_eq!(result.freshness, Freshness::Fresh { observed_at });
        } else {
            prop_assert_eq!(result.freshness, Freshness::Stale { observed_at });
        }
        prop_assert_eq!(
            result.standing,
            if trusted_flag {
                PublisherStanding::Trusted
            } else {
                PublisherStanding::Unknown
            }
        );
        prop_assert_eq!(result.listed, Some(listed_flag));
        prop_assert_eq!(
            result.shows_current_compatibility(),
            trusted_flag && expected_fresh && listed_flag
        );

        let unobserved_ctx = InspectContext {
            observation: None,
            ..ctx
        };
        let unobserved = inspect(&signed, &unobserved_ctx);
        prop_assert_eq!(unobserved.freshness, Freshness::Unobserved);
        prop_assert_eq!(unobserved.listed, None);
        prop_assert!(!unobserved.shows_current_compatibility());
    }

    #[test]
    fn inspect_requires_fail_closed_and_contract_pin_mismatch(
        name in non_blank_ident(),
        version in non_blank_ident(),
        target in non_blank_ident(),
        req_profile in non_blank_ident(),
        seed in any::<[u8; 32]>(),
    ) {
        let embedded = ShellContract::embedded().map_err(TestCaseError::fail)?;
        let mut listing = valid_listing_for_embedded(
            name,
            version,
            b"artifact-req".to_vec(),
            b"rep".to_vec(),
            target.clone(),
        )?;
        let report = matching_report_bytes(&listing, true, &target)?;
        listing.evidence = vec![ListingEvidence {
            kind: CONFORMANCE_REPORT_EVIDENCE.to_owned(),
            digest: blake3_digest(&report),
        }];
        listing.requires.push(req_profile);

        let key = SigningKey::from_bytes(&seed);
        let bundle = publish_listing(&listing, 1, &key)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let signed = read_listing(&bundle.to_bytes())
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        let trusted = BTreeSet::from([signed.publisher.clone()]);
        let empty = BTreeSet::new();
        let reports = vec![report.clone()];
        let ctx = InspectContext {
            contract: embedded,
            trusted_publishers: &trusted,
            reports: &reports,
            trusted_verifiers: &empty,
            verifications: &[],
            observation: Some(RegistryObservation {
                registry: "primary".to_owned(),
                observed_at: 100,
                listed: true,
            }),
            now: 100,
            max_age_secs: 60,
        };
        let inspected = inspect(&signed, &ctx);
        prop_assert!(matches!(inspected.compatibility, Compatibility::Incompatible(_)));
        prop_assert!(!inspected.shows_current_compatibility());

        // Clearing `requires` but bumping `contract.revision` also fails compatibility.
        let mut rev_mismatch = listing;
        rev_mismatch.requires.clear();
        rev_mismatch.contract.revision = embedded.revision.wrapping_add(1);
        let rev_bundle = publish_listing(&rev_mismatch, 2, &key)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let rev_signed = read_listing(&rev_bundle.to_bytes())
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let rev_inspected = inspect(&rev_signed, &ctx);
        prop_assert!(matches!(rev_inspected.compatibility, Compatibility::Incompatible(_)));
        prop_assert!(!rev_inspected.shows_current_compatibility());
    }

    #[test]
    fn inspect_evidence_standing_and_reproduced_verifier_isolation(
        name in non_blank_ident(),
        version in non_blank_ident(),
        target in non_blank_ident(),
        pub_seed in any::<[u8; 32]>(),
        ver_seed in any::<[u8; 32]>(),
    ) {
        prop_assume!(pub_seed != ver_seed);
        let embedded = ShellContract::embedded().map_err(TestCaseError::fail)?;
        let mut listing = valid_listing_for_embedded(
            name,
            version,
            b"artifact-ev".to_vec(),
            b"placeholder".to_vec(),
            target.clone(),
        )?;
        let report = matching_report_bytes(&listing, true, &target)?;
        listing.evidence = vec![ListingEvidence {
            kind: CONFORMANCE_REPORT_EVIDENCE.to_owned(),
            digest: blake3_digest(&report),
        }];

        let pub_key = SigningKey::from_bytes(&pub_seed);
        let ver_key = SigningKey::from_bytes(&ver_seed);
        let signed_listing = read_listing(
            &publish_listing(&listing, 1, &pub_key)
                .map_err(|e| TestCaseError::fail(e.to_string()))?
                .to_bytes(),
        )
        .map_err(|e| TestCaseError::fail(e.to_string()))?;

        let trusted_pub = BTreeSet::from([signed_listing.publisher.clone()]);
        let empty = BTreeSet::new();

        // Missing report.
        let missing = inspect(
            &signed_listing,
            &InspectContext {
                contract: embedded,
                trusted_publishers: &trusted_pub,
                reports: &[],
                trusted_verifiers: &empty,
                verifications: &[],
                observation: None,
                now: 100,
                max_age_secs: 60,
            },
        );
        prop_assert!(matches!(missing.evidence, EvidenceStanding::Missing(_)));

        // Publisher self-verification must never upgrade SelfReported -> Reproduced.
        let self_ver = ShellVerification::of_report(&listing, &report)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let signed_self_ver = read_verification(
            &publish_verification(&self_ver, 1, &pub_key)
                .map_err(|e| TestCaseError::fail(e.to_string()))?
                .to_bytes(),
        )
        .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let reports = vec![report.clone()];
        let self_ver_list = vec![signed_self_ver];
        let self_only = inspect(
            &signed_listing,
            &InspectContext {
                contract: embedded,
                trusted_publishers: &trusted_pub,
                reports: &reports,
                trusted_verifiers: &trusted_pub,
                verifications: &self_ver_list,
                observation: None,
                now: 100,
                max_age_secs: 60,
            },
        );
        prop_assert_eq!(self_only.evidence, EvidenceStanding::Passed(EvidenceBasis::SelfReported));
        prop_assert!(self_only.verified_by.is_empty());

        // Independent trusted verifier upgrades SelfReported -> Reproduced.
        let signed_ind_ver = read_verification(
            &publish_verification(&self_ver, 1, &ver_key)
                .map_err(|e| TestCaseError::fail(e.to_string()))?
                .to_bytes(),
        )
        .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let trusted_verifiers = BTreeSet::from([signed_ind_ver.verifier.clone()]);
        let ind_ver_list = vec![signed_ind_ver.clone()];
        let reproduced = inspect(
            &signed_listing,
            &InspectContext {
                contract: embedded,
                trusted_publishers: &trusted_pub,
                reports: &reports,
                trusted_verifiers: &trusted_verifiers,
                verifications: &ind_ver_list,
                observation: None,
                now: 100,
                max_age_secs: 60,
            },
        );
        prop_assert_eq!(reproduced.evidence, EvidenceStanding::Passed(EvidenceBasis::Reproduced));
        prop_assert!(reproduced.verified_by.contains(&signed_ind_ver.verifier));
    }
}
