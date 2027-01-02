//! Additive property-based audit tests for `id_worlds::shell_listing`
//! (batch `20261228-062855`, `Refs #20785`).
//!
//! Covers:
//! 1. `extensions` and `exclusions` lossless round-trip through `to_bytes` ->
//!    `parse` -> `publish_listing` -> `read_listing`, plus fail-closed
//!    `Compatibility::Incompatible` for any non-empty `requires` entry.
//! 2. Exact `Freshness` boundary (`now.saturating_sub(observed_at) <= max_age_secs`),
//!    `Unobserved` handling, future-timestamp saturation, and `listed == false`
//!    gating on `shows_current_compatibility()`.
//! 3. `EvidenceBasis::Reproduced` invariants: publisher self-verification
//!    exclusion, untrusted verifier exclusion, full-report-coverage requirement,
//!    and cross-category bundle decoding rejection (`NotAListing` / `NotAVerification`).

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
use serde_json::{Value, json};

fn make_passing_report(
    contract: &ShellContract,
    artifact: &ListingArtifact,
    target: &str,
    statement: &ListingStatement,
    salt: &str,
) -> Result<Vec<u8>, serde_json::Error> {
    let full_digest = contract_digest();
    let hex_only = full_digest.strip_prefix("blake3:").unwrap_or(&full_digest);
    let report = json!({
        "schema": "id-shell-conformance-report",
        "schema_version": 1,
        "profile": "strict-public/v1",
        "passed": true,
        "salt": salt,
        "contract": {
            "version": contract.version,
            "revision": contract.revision,
            "digest": {
                "algorithm": "blake3",
                "value": hex_only,
            }
        },
        "checks": [
            {
                "artifact": {
                    "name": artifact.name,
                    "version": artifact.version,
                    "digest": artifact.digest,
                },
                "target": target,
                "statement": statement,
                "checks": [
                    { "outcome": "pass" }
                ]
            }
        ]
    });
    serde_json::to_vec(&report)
}

fn base_listing(
    contract: &ShellContract,
    name: String,
    version: String,
    report_digests: Vec<String>,
    requires: Vec<String>,
    exclusions: Vec<String>,
    extensions: BTreeMap<String, Value>,
) -> ShellListing {
    ShellListing {
        profile: SHELL_LISTING_PROFILE.to_owned(),
        profile_version: SHELL_LISTING_PROFILE_VERSION,
        requires,
        artifact: ListingArtifact {
            name,
            version,
            digest: blake3_digest(b"audit-shell-artifact-bytes"),
        },
        source: ListingSource {
            location: "https://example.invalid/audit-shell".to_owned(),
            license: "Apache-2.0".to_owned(),
        },
        targets: vec!["x86_64-unknown-linux-gnu".to_owned()],
        contract: ListingContractPin {
            version: contract.version,
            revision: contract.revision,
            digest: contract_digest(),
        },
        statement: ListingStatement {
            sends: BTreeSet::from(["chat".to_owned()]),
            presents: BTreeSet::from(["view".to_owned()]),
            providers: Vec::new(),
            workflow: vec!["chat".to_owned()],
        },
        exclusions,
        evidence: report_digests
            .into_iter()
            .map(|digest| ListingEvidence {
                kind: CONFORMANCE_REPORT_EVIDENCE.to_owned(),
                digest,
            })
            .collect(),
        extensions,
    }
}

proptest! {
    #[test]
    fn shell_listing_extensions_and_exclusions_roundtrip_and_unknown_requires_fail_closed(
        name in "[a-z][a-z0-9-]{1,12}",
        version in "[0-9]\\.[0-9]\\.[0-9]",
        req_profile in "[a-z][a-z0-9-]{2,12}",
        exclusions in prop::collection::vec("[a-z][a-z0-9_-]{1,10}", 0..=4),
        ext_pairs in prop::collection::vec(("[a-z][a-z0-9_]{1,8}", "[a-z0-9]{1,12}"), 0..=4),
    ) {
        let Ok(contract) = ShellContract::embedded() else {
            return Err(TestCaseError::fail("embedded contract failed"));
        };
        let extensions: BTreeMap<String, Value> = ext_pairs
            .into_iter()
            .map(|(k, v)| (k, Value::String(v)))
            .collect();

        let dummy_digest = blake3_digest(b"placeholder-report");
        let listing = base_listing(
            contract,
            name,
            version,
            vec![dummy_digest],
            vec![req_profile],
            exclusions,
            extensions,
        );

        let Ok(raw_bytes) = listing.to_bytes() else {
            return Err(TestCaseError::fail("to_bytes failed"));
        };
        let Ok(reparsed) = ShellListing::parse(&raw_bytes) else {
            return Err(TestCaseError::fail("parse failed"));
        };
        prop_assert_eq!(&reparsed, &listing);

        let key = SigningKey::from_bytes(&[42u8; 32]);
        let Ok(bundle) = publish_listing(&listing, 1, &key) else {
            return Err(TestCaseError::fail("publish_listing failed"));
        };
        let Ok(signed) = read_listing(&bundle.to_bytes()) else {
            return Err(TestCaseError::fail("read_listing failed"));
        };
        prop_assert_eq!(&signed.listing, &listing);

        let trusted = BTreeSet::from([signed.publisher.clone()]);
        let empty_verifiers = BTreeSet::new();
        let ctx = InspectContext {
            contract,
            trusted_publishers: &trusted,
            reports: &[],
            trusted_verifiers: &empty_verifiers,
            verifications: &[],
            observation: Some(RegistryObservation {
                registry: "https://registry.invalid".to_owned(),
                observed_at: 1_000,
                listed: true,
            }),
            now: 1_000,
            max_age_secs: 600,
        };
        let out = inspect(&signed, &ctx);
        prop_assert!(matches!(out.compatibility, Compatibility::Incompatible(_)));
        prop_assert!(!out.shows_current_compatibility());
    }

    #[test]
    fn inspect_freshness_boundary_and_listed_flag_gating(
        observed_at in 1_000u64..=100_000u64,
        max_age_secs in 0u64..=5_000u64,
        age_delta in 0u64..=10_000u64,
        future_skew in any::<bool>(),
        listed in any::<bool>(),
        unobserved in any::<bool>(),
    ) {
        let Ok(contract) = ShellContract::embedded() else {
            return Err(TestCaseError::fail("embedded contract failed"));
        };
        let artifact = ListingArtifact {
            name: "fresh-shell".to_owned(),
            version: "1.0.0".to_owned(),
            digest: blake3_digest(b"audit-shell-artifact-bytes"),
        };
        let statement = ListingStatement {
            sends: BTreeSet::from(["chat".to_owned()]),
            presents: BTreeSet::from(["view".to_owned()]),
            providers: Vec::new(),
            workflow: vec!["chat".to_owned()],
        };
        let Ok(report_bytes) = make_passing_report(
            contract,
            &artifact,
            "x86_64-unknown-linux-gnu",
            &statement,
            "freshness",
        ) else {
            return Err(TestCaseError::fail("make_passing_report failed"));
        };
        let report_digest = blake3_digest(&report_bytes);
        let listing = base_listing(
            contract,
            artifact.name,
            artifact.version,
            vec![report_digest],
            Vec::new(),
            Vec::new(),
            BTreeMap::new(),
        );
        let key = SigningKey::from_bytes(&[7u8; 32]);
        let Ok(bundle) = publish_listing(&listing, 1, &key) else {
            return Err(TestCaseError::fail("publish_listing failed"));
        };
        let Ok(signed) = read_listing(&bundle.to_bytes()) else {
            return Err(TestCaseError::fail("read_listing failed"));
        };

        let now = if future_skew {
            observed_at.saturating_sub(age_delta)
        } else {
            observed_at.saturating_add(age_delta)
        };
        let observation = if unobserved {
            None
        } else {
            Some(RegistryObservation {
                registry: "https://registry.invalid".to_owned(),
                observed_at,
                listed,
            })
        };

        let trusted = BTreeSet::from([signed.publisher.clone()]);
        let empty_verifiers = BTreeSet::new();
        let reports = vec![report_bytes];
        let ctx = InspectContext {
            contract,
            trusted_publishers: &trusted,
            reports: &reports,
            trusted_verifiers: &empty_verifiers,
            verifications: &[],
            observation,
            now,
            max_age_secs,
        };
        let out = inspect(&signed, &ctx);
        prop_assert_eq!(out.standing, PublisherStanding::Trusted);
        prop_assert_eq!(&out.compatibility, &Compatibility::Matches);
        prop_assert_eq!(&out.evidence, &EvidenceStanding::Passed(EvidenceBasis::SelfReported));

        if unobserved {
            prop_assert_eq!(out.freshness, Freshness::Unobserved);
            prop_assert_eq!(out.listed, None);
            prop_assert!(!out.shows_current_compatibility());
        } else {
            let expected_fresh = now.saturating_sub(observed_at) <= max_age_secs;
            if expected_fresh {
                prop_assert_eq!(out.freshness, Freshness::Fresh { observed_at });
            } else {
                prop_assert_eq!(out.freshness, Freshness::Stale { observed_at });
            }
            prop_assert_eq!(out.listed, Some(listed));
            prop_assert_eq!(out.shows_current_compatibility(), expected_fresh && listed);
        }
    }

    #[test]
    fn reproduced_evidence_excludes_publisher_self_verification_and_requires_all_reports(
        pub_seed in 1u8..=80u8,
        ver_seed in 81u8..=160u8,
        cover_second_report in any::<bool>(),
        trust_verifier in any::<bool>(),
    ) {
        let Ok(contract) = ShellContract::embedded() else {
            return Err(TestCaseError::fail("embedded contract failed"));
        };
        let artifact = ListingArtifact {
            name: "verify-shell".to_owned(),
            version: "2.1.0".to_owned(),
            digest: blake3_digest(b"audit-shell-artifact-bytes"),
        };
        let statement = ListingStatement {
            sends: BTreeSet::from(["chat".to_owned()]),
            presents: BTreeSet::from(["view".to_owned()]),
            providers: Vec::new(),
            workflow: vec!["chat".to_owned()],
        };
        let Ok(r1) = make_passing_report(
            contract,
            &artifact,
            "x86_64-unknown-linux-gnu",
            &statement,
            "report-1",
        ) else {
            return Err(TestCaseError::fail("r1 failed"));
        };
        let Ok(r2) = make_passing_report(
            contract,
            &artifact,
            "x86_64-unknown-linux-gnu",
            &statement,
            "report-2",
        ) else {
            return Err(TestCaseError::fail("r2 failed"));
        };
        let listing = base_listing(
            contract,
            artifact.name,
            artifact.version,
            vec![blake3_digest(&r1), blake3_digest(&r2)],
            Vec::new(),
            Vec::new(),
            BTreeMap::new(),
        );

        let pub_key = SigningKey::from_bytes(&[pub_seed; 32]);
        let ver_key = SigningKey::from_bytes(&[ver_seed; 32]);

        let Ok(listing_bundle) = publish_listing(&listing, 1, &pub_key) else {
            return Err(TestCaseError::fail("publish_listing failed"));
        };
        // Cross-category rejection: a listing bundle is not a verification.
        prop_assert!(matches!(
            read_verification(&listing_bundle.to_bytes()),
            Err(ListingError::NotAVerification)
        ));
        let Ok(signed_listing) = read_listing(&listing_bundle.to_bytes()) else {
            return Err(TestCaseError::fail("read_listing failed"));
        };

        let Ok(v1) = ShellVerification::of_report(&listing, &r1) else {
            return Err(TestCaseError::fail("of_report r1 failed"));
        };
        let Ok(v2) = ShellVerification::of_report(&listing, &r2) else {
            return Err(TestCaseError::fail("of_report r2 failed"));
        };

        // Publisher attempts to self-verify both reports; must never count.
        let Ok(self_b1) = publish_verification(&v1, 1, &pub_key) else {
            return Err(TestCaseError::fail("self_b1 failed"));
        };
        // Cross-category rejection: a verification bundle is not a listing.
        prop_assert!(matches!(
            read_listing(&self_b1.to_bytes()),
            Err(ListingError::NotAListing)
        ));
        let Ok(self_b2) = publish_verification(&v2, 2, &pub_key) else {
            return Err(TestCaseError::fail("self_b2 failed"));
        };
        let Ok(self_s1) = read_verification(&self_b1.to_bytes()) else {
            return Err(TestCaseError::fail("self_s1 failed"));
        };
        let Ok(self_s2) = read_verification(&self_b2.to_bytes()) else {
            return Err(TestCaseError::fail("self_s2 failed"));
        };

        let Ok(ind_b1) = publish_verification(&v1, 1, &ver_key) else {
            return Err(TestCaseError::fail("ind_b1 failed"));
        };
        let Ok(ind_s1) = read_verification(&ind_b1.to_bytes()) else {
            return Err(TestCaseError::fail("ind_s1 failed"));
        };
        let verifier_id = ind_s1.verifier.clone();

        let mut verifications = vec![self_s1, self_s2, ind_s1];
        if cover_second_report {
            let Ok(ind_b2) = publish_verification(&v2, 2, &ver_key) else {
                return Err(TestCaseError::fail("ind_b2 failed"));
            };
            let Ok(ind_s2) = read_verification(&ind_b2.to_bytes()) else {
                return Err(TestCaseError::fail("ind_s2 failed"));
            };
            verifications.push(ind_s2);
        }

        let trusted_publishers = BTreeSet::from([signed_listing.publisher.clone()]);
        let mut trusted_verifiers = BTreeSet::from([signed_listing.publisher.clone()]);
        if trust_verifier {
            trusted_verifiers.insert(verifier_id.clone());
        }
        let reports = vec![r1, r2];
        let ctx = InspectContext {
            contract,
            trusted_publishers: &trusted_publishers,
            reports: &reports,
            trusted_verifiers: &trusted_verifiers,
            verifications: &verifications,
            observation: Some(RegistryObservation {
                registry: "https://registry.invalid".to_owned(),
                observed_at: 2_000,
                listed: true,
            }),
            now: 2_000,
            max_age_secs: 600,
        };
        let out = inspect(&signed_listing, &ctx);
        prop_assert!(!out.verified_by.contains(&signed_listing.publisher));

        if trust_verifier && cover_second_report {
            prop_assert_eq!(out.evidence, EvidenceStanding::Passed(EvidenceBasis::Reproduced));
            prop_assert!(out.verified_by.contains(&verifier_id));
        } else {
            prop_assert_eq!(out.evidence, EvidenceStanding::Passed(EvidenceBasis::SelfReported));
            prop_assert!(out.verified_by.is_empty());
        }
    }
}
