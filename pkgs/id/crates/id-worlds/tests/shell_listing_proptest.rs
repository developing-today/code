//! Property-based tests for [`id_worlds::shell_listing`].
//!
//! Covers strict listing parsing and bundle round-trips, fail-closed
//! compatibility checks, freshness boundary arithmetic, conformance report
//! evidence standing transitions, independent verifier trust isolation,
//! and the `shows_current_compatibility` conjunction invariant.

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

fn make_report_bytes(
    contract: &ShellContract,
    artifact: &ListingArtifact,
    target: &str,
    statement: &ListingStatement,
    passed: bool,
) -> Result<Vec<u8>, TestCaseError> {
    let full_digest = contract_digest();
    let hex_only = full_digest
        .strip_prefix("blake3:")
        .ok_or_else(|| TestCaseError::fail("contract_digest missing blake3: prefix"))?;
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
                "value": hex_only
            }
        },
        "checks": [
            {
                "artifact": {
                    "name": artifact.name,
                    "version": artifact.version,
                    "digest": artifact.digest
                },
                "target": target,
                "statement": statement,
                "checks": [
                    {"name": "recorded-session", "outcome": if passed { "pass" } else { "fail" }}
                ]
            }
        ]
    });
    serde_json::to_vec(&report).map_err(|e| TestCaseError::fail(format!("encode report: {e}")))
}

fn make_valid_listing(
    contract: &ShellContract,
    name: &str,
    version: &str,
    artifact_bytes: &[u8],
    target: &str,
    report_digest: String,
) -> ShellListing {
    let mut sends = BTreeSet::new();
    sends.insert("join".to_owned());
    let mut presents = BTreeSet::new();
    presents.insert("welcome".to_owned());
    ShellListing {
        profile: SHELL_LISTING_PROFILE.to_owned(),
        profile_version: SHELL_LISTING_PROFILE_VERSION,
        requires: Vec::new(),
        artifact: ListingArtifact {
            name: name.to_owned(),
            version: version.to_owned(),
            digest: blake3_digest(artifact_bytes),
        },
        source: ListingSource {
            location: "https://example.invalid/shell".to_owned(),
            license: "MIT".to_owned(),
        },
        targets: vec![target.to_owned()],
        contract: ListingContractPin {
            version: contract.version,
            revision: contract.revision,
            digest: contract_digest(),
        },
        statement: ListingStatement {
            sends,
            presents,
            providers: Vec::new(),
            workflow: vec!["join".to_owned()],
        },
        exclusions: Vec::new(),
        evidence: vec![ListingEvidence {
            kind: CONFORMANCE_REPORT_EVIDENCE.to_owned(),
            digest: report_digest,
        }],
        extensions: BTreeMap::new(),
    }
}

proptest! {
    #[test]
    fn listing_parse_and_signed_bundle_roundtrip(
        key_seed in any::<[u8; 32]>(),
        name in "[a-z][a-z0-9-]{1,12}",
        art_ver in "[0-9]{1,2}\\.[0-9]{1,2}\\.[0-9]{1,2}",
        bundle_ver in 1_u64..1000_u64,
        artifact_payload in prop::collection::vec(any::<u8>(), 1..32),
        report_payload in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let contract = ShellContract::embedded()
            .map_err(|e| TestCaseError::fail(format!("embedded contract: {e}")))?;
        let listing = make_valid_listing(
            contract,
            &name,
            &art_ver,
            &artifact_payload,
            "x86_64-unknown-linux-gnu",
            blake3_digest(&report_payload),
        );

        let bytes = listing
            .to_bytes()
            .map_err(|e| TestCaseError::fail(format!("to_bytes: {e}")))?;
        let parsed = ShellListing::parse(&bytes)
            .map_err(|e| TestCaseError::fail(format!("parse: {e}")))?;
        prop_assert_eq!(&parsed, &listing);

        let signer = SigningKey::from_bytes(&key_seed);
        let bundle = publish_listing(&listing, bundle_ver, &signer)
            .map_err(|e| TestCaseError::fail(format!("publish_listing: {e}")))?;
        let signed = read_listing(&bundle.to_bytes())
            .map_err(|e| TestCaseError::fail(format!("read_listing: {e}")))?;

        prop_assert_eq!(signed.version, bundle_ver);
        prop_assert_eq!(signed.listing, listing);
        prop_assert_eq!(signed.name, format!("shell-listing:{name}"));
    }

    #[test]
    fn listing_parse_rejects_malformed_profiles_empty_fields_and_bad_digests(
        bad_version in (0_u32..100_u32).prop_filter("non-v1", |&v| v != SHELL_LISTING_PROFILE_VERSION),
        bad_profile in "[a-z-]{1,12}".prop_filter("non-profile", |s| s != SHELL_LISTING_PROFILE),
        bad_hex in "[A-F0-9]{10,40}",
    ) {
        let contract = ShellContract::embedded()
            .map_err(|e| TestCaseError::fail(format!("embedded contract: {e}")))?;
        let base = make_valid_listing(
            contract,
            "demo-shell",
            "1.0.0",
            b"bin",
            "x86_64-unknown-linux-gnu",
            blake3_digest(b"report"),
        );

        // Wrong profile version.
        let mut wrong_ver = base.clone();
        wrong_ver.profile_version = bad_version;
        let bytes_ver = wrong_ver
            .to_bytes()
            .map_err(|e| TestCaseError::fail(format!("to_bytes: {e}")))?;
        prop_assert!(matches!(ShellListing::parse(&bytes_ver), Err(ListingError::Malformed(_))));

        // Wrong profile name.
        let mut wrong_prof = base.clone();
        wrong_prof.profile = bad_profile;
        let bytes_prof = wrong_prof
            .to_bytes()
            .map_err(|e| TestCaseError::fail(format!("to_bytes: {e}")))?;
        prop_assert!(matches!(ShellListing::parse(&bytes_prof), Err(ListingError::Malformed(_))));

        // Empty targets.
        let mut no_targets = base.clone();
        no_targets.targets.clear();
        let bytes_nt = no_targets
            .to_bytes()
            .map_err(|e| TestCaseError::fail(format!("to_bytes: {e}")))?;
        prop_assert!(matches!(ShellListing::parse(&bytes_nt), Err(ListingError::Malformed(_))));

        // Malformed artifact digest.
        let mut bad_art = base;
        bad_art.artifact.digest = format!("blake3:{bad_hex}");
        let bytes_ba = bad_art
            .to_bytes()
            .map_err(|e| TestCaseError::fail(format!("to_bytes: {e}")))?;
        prop_assert!(matches!(ShellListing::parse(&bytes_ba), Err(ListingError::Malformed(_))));
    }

    #[test]
    fn compatibility_fails_closed_on_unknown_requires_or_contract_mismatch(
        key_seed in any::<[u8; 32]>(),
        req_profile in "[a-z][a-z0-9-]{2,12}",
        rev_delta in 1_u32..50_u32,
    ) {
        let contract = ShellContract::embedded()
            .map_err(|e| TestCaseError::fail(format!("embedded contract: {e}")))?;
        let signer = SigningKey::from_bytes(&key_seed);
        let base = make_valid_listing(
            contract,
            "compat-shell",
            "0.1.0",
            b"artifact",
            "x86_64-unknown-linux-gnu",
            blake3_digest(b"rep"),
        );

        let empty_set = BTreeSet::new();

        // Exact match -> Compatible.
        let b_ok = publish_listing(&base, 1, &signer)
            .map_err(|e| TestCaseError::fail(format!("publish ok: {e}")))?;
        let s_ok = read_listing(&b_ok.to_bytes())
            .map_err(|e| TestCaseError::fail(format!("read ok: {e}")))?;
        let ctx = InspectContext {
            contract,
            trusted_publishers: &empty_set,
            reports: &[],
            trusted_verifiers: &empty_set,
            verifications: &[],
            observation: None,
            now: 100,
            max_age_secs: 60,
        };
        prop_assert_eq!(inspect(&s_ok, &ctx).compatibility, Compatibility::Matches);

        // Unknown required profile -> Incompatible.
        let mut with_req = base.clone();
        with_req.requires.push(req_profile);
        let b_req = publish_listing(&with_req, 2, &signer)
            .map_err(|e| TestCaseError::fail(format!("publish req: {e}")))?;
        let s_req = read_listing(&b_req.to_bytes())
            .map_err(|e| TestCaseError::fail(format!("read req: {e}")))?;
        prop_assert!(matches!(
            inspect(&s_req, &ctx).compatibility,
            Compatibility::Incompatible(_)
        ));

        // Contract revision mismatch -> Incompatible.
        let mut wrong_rev = base;
        wrong_rev.contract.revision = contract.revision.saturating_add(rev_delta);
        let b_rev = publish_listing(&wrong_rev, 3, &signer)
            .map_err(|e| TestCaseError::fail(format!("publish rev: {e}")))?;
        let s_rev = read_listing(&b_rev.to_bytes())
            .map_err(|e| TestCaseError::fail(format!("read rev: {e}")))?;
        prop_assert!(matches!(
            inspect(&s_rev, &ctx).compatibility,
            Compatibility::Incompatible(_)
        ));
    }

    #[test]
    fn freshness_boundary_and_observation_flags(
        key_seed in any::<[u8; 32]>(),
        observed_at in 0_u64..1_000_000_u64,
        now in 0_u64..1_000_000_u64,
        max_age_secs in 0_u64..500_000_u64,
        listed in any::<bool>(),
    ) {
        let contract = ShellContract::embedded()
            .map_err(|e| TestCaseError::fail(format!("embedded contract: {e}")))?;
        let signer = SigningKey::from_bytes(&key_seed);
        let listing = make_valid_listing(
            contract,
            "fresh-shell",
            "1.0.0",
            b"art",
            "aarch64-apple-darwin",
            blake3_digest(b"r"),
        );
        let bundle = publish_listing(&listing, 1, &signer)
            .map_err(|e| TestCaseError::fail(format!("publish: {e}")))?;
        let signed = read_listing(&bundle.to_bytes())
            .map_err(|e| TestCaseError::fail(format!("read: {e}")))?;

        let empty_set = BTreeSet::new();
        let ctx = InspectContext {
            contract,
            trusted_publishers: &empty_set,
            reports: &[],
            trusted_verifiers: &empty_set,
            verifications: &[],
            observation: Some(RegistryObservation {
                registry: "reg-a".to_owned(),
                observed_at,
                listed,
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
        prop_assert_eq!(result.listed, Some(listed));
        prop_assert_eq!(result.observed, Some(("reg-a".to_owned(), observed_at)));
    }

    #[test]
    fn evidence_standing_transitions_and_self_vs_independent_verifier(
        pub_seed in any::<[u8; 32]>(),
        ver_delta in 1_u8..=255_u8,
        name in "[a-z][a-z0-9]{1,8}",
    ) {
        let contract = ShellContract::embedded()
            .map_err(|e| TestCaseError::fail(format!("embedded contract: {e}")))?;
        let pub_key = SigningKey::from_bytes(&pub_seed);
        let mut ver_seed = pub_seed;
        ver_seed[0] = ver_seed[0].wrapping_add(ver_delta);
        let ver_key = SigningKey::from_bytes(&ver_seed);

        let target = "x86_64-unknown-linux-gnu";
        let artifact = ListingArtifact {
            name: name.clone(),
            version: "1.2.3".to_owned(),
            digest: blake3_digest(b"shell-binary"),
        };
        let mut sends = BTreeSet::new();
        sends.insert("join".to_owned());
        let mut presents = BTreeSet::new();
        presents.insert("welcome".to_owned());
        let statement = ListingStatement {
            sends,
            presents,
            providers: Vec::new(),
            workflow: vec!["join".to_owned()],
        };

        let pass_report = make_report_bytes(contract, &artifact, target, &statement, true)?;
        let listing = make_valid_listing(
            contract,
            &name,
            "1.2.3",
            b"shell-binary",
            target,
            blake3_digest(&pass_report),
        );
        let bundle = publish_listing(&listing, 1, &pub_key)
            .map_err(|e| TestCaseError::fail(format!("publish: {e}")))?;
        let signed = read_listing(&bundle.to_bytes())
            .map_err(|e| TestCaseError::fail(format!("read: {e}")))?;

        let mut trusted_publishers = BTreeSet::new();
        trusted_publishers.insert(signed.publisher.clone());

        // Missing report -> Missing.
        let empty_set = BTreeSet::new();
        let ctx_missing = InspectContext {
            contract,
            trusted_publishers: &trusted_publishers,
            reports: &[],
            trusted_verifiers: &empty_set,
            verifications: &[],
            observation: None,
            now: 100,
            max_age_secs: 60,
        };
        prop_assert!(matches!(
            inspect(&signed, &ctx_missing).evidence,
            EvidenceStanding::Missing(_)
        ));

        // Passing report, no verifications -> Passed(SelfReported).
        let reports = vec![pass_report.clone()];
        let ctx_self = InspectContext {
            contract,
            trusted_publishers: &trusted_publishers,
            reports: &reports,
            trusted_verifiers: &trusted_publishers, // even if publisher is in trusted_verifiers
            verifications: &[],
            observation: Some(RegistryObservation {
                registry: "reg".to_owned(),
                observed_at: 90,
                listed: true,
            }),
            now: 100,
            max_age_secs: 60,
        };
        let insp_self = inspect(&signed, &ctx_self);
        prop_assert_eq!(
            insp_self.evidence.clone(),
            EvidenceStanding::Passed(EvidenceBasis::SelfReported)
        );
        prop_assert!(insp_self.verified_by.is_empty());
        prop_assert!(insp_self.shows_current_compatibility());

        // Publisher self-verifying MUST NOT upgrade to Reproduced.
        let ver_doc = ShellVerification::of_report(&listing, &pass_report)
            .map_err(|e| TestCaseError::fail(format!("of_report: {e}")))?;
        let self_ver_bundle = publish_verification(&ver_doc, 1, &pub_key)
            .map_err(|e| TestCaseError::fail(format!("pub self ver: {e}")))?;
        let self_ver = read_verification(&self_ver_bundle.to_bytes())
            .map_err(|e| TestCaseError::fail(format!("read self ver: {e}")))?;
        let self_vers = vec![self_ver];
        let ctx_self_ver = InspectContext {
            verifications: &self_vers,
            ..ctx_self
        };
        let insp_self_ver = inspect(&signed, &ctx_self_ver);
        prop_assert_eq!(
            insp_self_ver.evidence,
            EvidenceStanding::Passed(EvidenceBasis::SelfReported)
        );
        prop_assert!(insp_self_ver.verified_by.is_empty());

        // Independent trusted verifier upgrades to Reproduced.
        let ind_ver_bundle = publish_verification(&ver_doc, 1, &ver_key)
            .map_err(|e| TestCaseError::fail(format!("pub ind ver: {e}")))?;
        let ind_ver = read_verification(&ind_ver_bundle.to_bytes())
            .map_err(|e| TestCaseError::fail(format!("read ind ver: {e}")))?;
        let mut trusted_verifiers = BTreeSet::new();
        trusted_verifiers.insert(ind_ver.verifier.clone());
        let ind_vers = vec![ind_ver.clone()];
        let ctx_ind = InspectContext {
            contract,
            trusted_publishers: &trusted_publishers,
            reports: &reports,
            trusted_verifiers: &trusted_verifiers,
            verifications: &ind_vers,
            observation: Some(RegistryObservation {
                registry: "reg".to_owned(),
                observed_at: 90,
                listed: true,
            }),
            now: 100,
            max_age_secs: 60,
        };
        let insp_ind = inspect(&signed, &ctx_ind);
        prop_assert_eq!(
            insp_ind.evidence,
            EvidenceStanding::Passed(EvidenceBasis::Reproduced)
        );
        prop_assert!(insp_ind.verified_by.contains(&ind_ver.verifier));
    }

    #[test]
    fn shows_current_compatibility_is_exact_conjunction(
        key_seed in any::<[u8; 32]>(),
        trust_pub in any::<bool>(),
        listed in any::<bool>(),
        fresh in any::<bool>(),
        include_report in any::<bool>(),
    ) {
        let contract = ShellContract::embedded()
            .map_err(|e| TestCaseError::fail(format!("embedded contract: {e}")))?;
        let signer = SigningKey::from_bytes(&key_seed);
        let artifact = ListingArtifact {
            name: "conj-shell".to_owned(),
            version: "1.0.0".to_owned(),
            digest: blake3_digest(b"conj-bin"),
        };
        let mut sends = BTreeSet::new();
        sends.insert("join".to_owned());
        let mut presents = BTreeSet::new();
        presents.insert("welcome".to_owned());
        let statement = ListingStatement {
            sends,
            presents,
            providers: Vec::new(),
            workflow: vec!["join".to_owned()],
        };
        let report = make_report_bytes(
            contract,
            &artifact,
            "x86_64-unknown-linux-gnu",
            &statement,
            true,
        )?;
        let listing = make_valid_listing(
            contract,
            "conj-shell",
            "1.0.0",
            b"conj-bin",
            "x86_64-unknown-linux-gnu",
            blake3_digest(&report),
        );
        let bundle = publish_listing(&listing, 1, &signer)
            .map_err(|e| TestCaseError::fail(format!("publish: {e}")))?;
        let signed = read_listing(&bundle.to_bytes())
            .map_err(|e| TestCaseError::fail(format!("read: {e}")))?;

        let mut trusted_publishers = BTreeSet::new();
        if trust_pub {
            trusted_publishers.insert(signed.publisher.clone());
        }
        let reports = if include_report { vec![report] } else { Vec::new() };
        let empty_set = BTreeSet::new();
        let ctx = InspectContext {
            contract,
            trusted_publishers: &trusted_publishers,
            reports: &reports,
            trusted_verifiers: &empty_set,
            verifications: &[],
            observation: Some(RegistryObservation {
                registry: "reg".to_owned(),
                observed_at: if fresh { 95 } else { 10 },
                listed,
            }),
            now: 100,
            max_age_secs: 20,
        };
        let insp = inspect(&signed, &ctx);
        prop_assert_eq!(
            insp.standing == PublisherStanding::Trusted,
            trust_pub
        );
        prop_assert_eq!(
            insp.shows_current_compatibility(),
            trust_pub && listed && fresh && include_report
        );
    }
}
