//! Property-based invariants for [`id_worlds::shell_listing`].
//!
//! Covers BLAKE3 digest formatting, strict `ShellListing::parse` round-trip
//! and rejection rules, signed bundle publish/read round-trips and tamper
//! rejection, `inspect` freshness and compatibility fail-closed rules,
//! `shows_current_compatibility` conjunction semantics, and independent
//! `ShellVerification` reproduction gating.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_worlds::shell_contract::ShellContract;
use id_worlds::shell_listing::{
    CONFORMANCE_REPORT_EVIDENCE, Compatibility, EvidenceBasis, EvidenceStanding, Freshness,
    InspectContext, ListingArtifact, ListingContractPin, ListingError, ListingEvidence,
    ListingSource, ListingStatement, PublisherStanding, RegistryObservation, SHELL_LISTING_PROFILE,
    SHELL_LISTING_PROFILE_VERSION, ShellListing, ShellVerification, SignedVerification,
    blake3_digest, contract_digest, inspect, publish_listing, publish_verification, read_listing,
    read_verification,
};
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use serde_json::json;

fn non_blank_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{0,15}"
}

fn target_triple() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("x86_64-unknown-linux-gnu".to_owned()),
        Just("aarch64-apple-darwin".to_owned()),
        Just("x86_64-pc-windows-msvc".to_owned()),
        Just("wasm32-unknown-unknown".to_owned()),
    ]
}

fn valid_statement() -> impl Strategy<Value = ListingStatement> {
    (
        prop::collection::btree_set(non_blank_ident(), 0..4),
        prop::collection::btree_set(non_blank_ident(), 0..4),
        prop::collection::vec(non_blank_ident(), 0..3),
        prop::collection::vec(non_blank_ident(), 0..4),
    )
        .prop_map(|(sends, presents, providers, workflow)| ListingStatement {
            sends,
            presents,
            providers,
            workflow,
        })
}

fn make_passing_report(
    artifact: &ListingArtifact,
    contract_version: u32,
    contract_revision: u32,
    contract_hex: &str,
    target: &str,
    statement: &ListingStatement,
    passed: bool,
) -> Result<Vec<u8>, serde_json::Error> {
    let report = json!({
        "schema": "id-shell-conformance-report",
        "schema_version": 1,
        "profile": "strict-public/v1",
        "passed": passed,
        "contract": {
            "version": contract_version,
            "revision": contract_revision,
            "digest": {
                "algorithm": "blake3",
                "value": contract_hex,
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
                    { "outcome": if passed { "pass" } else { "fail" } }
                ]
            }
        ]
    });
    serde_json::to_vec(&report)
}

fn valid_listing_with_report(
    contract: &ShellContract,
) -> impl Strategy<Value = (ShellListing, Vec<u8>)> {
    let contract_version = contract.version;
    let contract_revision = contract.revision;
    let embedded_digest = contract_digest();
    let embedded_hex = embedded_digest
        .strip_prefix("blake3:")
        .unwrap_or("")
        .to_owned();

    (
        non_blank_ident(),
        non_blank_ident(),
        prop::collection::vec(any::<u8>(), 1..32),
        non_blank_ident(),
        non_blank_ident(),
        target_triple(),
        valid_statement(),
        prop::collection::vec(non_blank_ident(), 0..3),
    )
        .prop_filter_map(
            "serialize report",
            move |(name, version, artifact_bytes, location, license, target, statement, exclusions)| {
                let artifact = ListingArtifact {
                    name,
                    version,
                    digest: blake3_digest(&artifact_bytes),
                };
                let report_bytes = make_passing_report(
                    &artifact,
                    contract_version,
                    contract_revision,
                    &embedded_hex,
                    &target,
                    &statement,
                    true,
                )
                .ok()?;
                let report_digest = blake3_digest(&report_bytes);
                let listing = ShellListing {
                    profile: SHELL_LISTING_PROFILE.to_owned(),
                    profile_version: SHELL_LISTING_PROFILE_VERSION,
                    requires: Vec::new(),
                    artifact,
                    source: ListingSource { location, license },
                    targets: vec![target],
                    contract: ListingContractPin {
                        version: contract_version,
                        revision: contract_revision,
                        digest: embedded_digest.clone(),
                    },
                    statement,
                    exclusions,
                    evidence: vec![ListingEvidence {
                        kind: CONFORMANCE_REPORT_EVIDENCE.to_owned(),
                        digest: report_digest,
                    }],
                    extensions: BTreeMap::new(),
                };
                Some((listing, report_bytes))
            },
        )
}

fn embedded_contract() -> Result<&'static ShellContract, TestCaseError> {
    ShellContract::embedded()
        .map_err(|err| TestCaseError::fail(format!("embedded contract unavailable: {err}")))
}

proptest! {
    #[test]
    fn blake3_digest_has_canonical_prefix_length_and_lowercase_hex(
        payload in prop::collection::vec(any::<u8>(), 0..256),
    ) {
        let digest = blake3_digest(&payload);
        prop_assert_eq!(&digest, &blake3_digest(&payload));
        let hex = digest.strip_prefix("blake3:");
        prop_assert!(hex.is_some());
        if let Some(hex) = hex {
            prop_assert_eq!(hex.len(), 64);
            prop_assert!(hex.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        }

        let cd = contract_digest();
        let cd_hex = cd.strip_prefix("blake3:");
        prop_assert!(cd_hex.is_some());
        if let Some(cd_hex) = cd_hex {
            prop_assert_eq!(cd_hex.len(), 64);
            prop_assert!(cd_hex.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        }
    }

    #[test]
    fn shell_listing_parse_roundtrips_and_rejects_broken_invariants(
        bad_profile in "[a-z-]{1,12}",
        bad_version in 2u32..100u32,
        artifact_name in non_blank_ident(),
        artifact_version in non_blank_ident(),
        location in non_blank_ident(),
        license in non_blank_ident(),
        target in target_triple(),
        statement in valid_statement(),
    ) {
        let contract = embedded_contract()?;
        let digest = contract_digest();
        let valid = ShellListing {
            profile: SHELL_LISTING_PROFILE.to_owned(),
            profile_version: SHELL_LISTING_PROFILE_VERSION,
            requires: Vec::new(),
            artifact: ListingArtifact {
                name: artifact_name,
                version: artifact_version,
                digest: blake3_digest(b"artifact"),
            },
            source: ListingSource { location, license },
            targets: vec![target],
            contract: ListingContractPin {
                version: contract.version,
                revision: contract.revision,
                digest,
            },
            statement,
            exclusions: Vec::new(),
            evidence: vec![ListingEvidence {
                kind: CONFORMANCE_REPORT_EVIDENCE.to_owned(),
                digest: blake3_digest(b"report"),
            }],
            extensions: BTreeMap::new(),
        };

        let bytes = valid
            .to_bytes()
            .map_err(|err| TestCaseError::fail(format!("to_bytes failed: {err}")))?;
        let parsed = ShellListing::parse(&bytes)
            .map_err(|err| TestCaseError::fail(format!("parse failed: {err}")))?;
        prop_assert_eq!(parsed, valid.clone());

        if bad_profile != SHELL_LISTING_PROFILE {
            let mut wrong = valid.clone();
            wrong.profile = bad_profile;
            let wrong_bytes = wrong
                .to_bytes()
                .map_err(|err| TestCaseError::fail(format!("to_bytes failed: {err}")))?;
            prop_assert!(matches!(
                ShellListing::parse(&wrong_bytes),
                Err(ListingError::Malformed(_))
            ));
        }

        let mut wrong_ver = valid.clone();
        wrong_ver.profile_version = bad_version;
        let wrong_ver_bytes = wrong_ver
            .to_bytes()
            .map_err(|err| TestCaseError::fail(format!("to_bytes failed: {err}")))?;
        prop_assert!(matches!(
            ShellListing::parse(&wrong_ver_bytes),
            Err(ListingError::Malformed(_))
        ));

        let mut empty_evidence = valid.clone();
        empty_evidence.evidence.clear();
        let empty_ev_bytes = empty_evidence
            .to_bytes()
            .map_err(|err| TestCaseError::fail(format!("to_bytes failed: {err}")))?;
        prop_assert!(matches!(
            ShellListing::parse(&empty_ev_bytes),
            Err(ListingError::Malformed(_))
        ));

        let mut bad_digest = valid;
        bad_digest.artifact.digest = "blake3:UPPERCASE".to_owned();
        let bad_digest_bytes = bad_digest
            .to_bytes()
            .map_err(|err| TestCaseError::fail(format!("to_bytes failed: {err}")))?;
        prop_assert!(matches!(
            ShellListing::parse(&bad_digest_bytes),
            Err(ListingError::Malformed(_))
        ));
    }

    #[test]
    fn publish_and_read_listing_roundtrip_and_reject_tampering(
        seed in any::<[u8; 32]>(),
        version in 1u64..10_000u64,
        flip_idx in 0usize..1024usize,
    ) {
        let contract = embedded_contract()?;
        let key = SigningKey::from_bytes(&seed);
        let listing = ShellListing {
            profile: SHELL_LISTING_PROFILE.to_owned(),
            profile_version: SHELL_LISTING_PROFILE_VERSION,
            requires: Vec::new(),
            artifact: ListingArtifact {
                name: "demo-shell".to_owned(),
                version: "0.1.0".to_owned(),
                digest: blake3_digest(&seed),
            },
            source: ListingSource {
                location: "https://example.invalid/demo-shell".to_owned(),
                license: "MIT".to_owned(),
            },
            targets: vec!["x86_64-unknown-linux-gnu".to_owned()],
            contract: ListingContractPin {
                version: contract.version,
                revision: contract.revision,
                digest: contract_digest(),
            },
            statement: ListingStatement {
                sends: BTreeSet::new(),
                presents: BTreeSet::new(),
                providers: Vec::new(),
                workflow: Vec::new(),
            },
            exclusions: Vec::new(),
            evidence: vec![ListingEvidence {
                kind: CONFORMANCE_REPORT_EVIDENCE.to_owned(),
                digest: blake3_digest(b"report-bytes"),
            }],
            extensions: BTreeMap::new(),
        };

        let bundle = publish_listing(&listing, version, &key)
            .map_err(|err| TestCaseError::fail(format!("publish_listing failed: {err}")))?;
        let encoded = bundle.to_bytes();
        let signed = read_listing(&encoded)
            .map_err(|err| TestCaseError::fail(format!("read_listing failed: {err}")))?;
        prop_assert_eq!(signed.listing, listing.clone());
        prop_assert_eq!(signed.version, version);
        prop_assert_eq!(signed.name, format!("shell-listing:{}", listing.artifact.name));
        let payload_bytes = listing
            .to_bytes()
            .map_err(|err| TestCaseError::fail(format!("to_bytes failed: {err}")))?;
        prop_assert_eq!(
            format!("blake3:{}", signed.content_hash),
            blake3_digest(&payload_bytes)
        );

        prop_assert!(matches!(
            read_verification(&encoded),
            Err(ListingError::NotAVerification)
        ));

        let mut tampered = encoded;
        if !tampered.is_empty() {
            let pos = flip_idx % tampered.len();
            tampered[pos] ^= 0x01;
            prop_assert!(read_listing(&tampered).is_err());
        }
    }

    #[test]
    fn inspect_freshness_compatibility_and_trust_conjunction(
        pub_seed in any::<[u8; 32]>(),
        now in 0u64..2_000_000_000u64,
        observed_at in 0u64..2_000_000_000u64,
        max_age_secs in 0u64..100_000u64,
        trusted_pub in any::<bool>(),
        listed_flag in any::<bool>(),
        has_observation in any::<bool>(),
        add_unknown_requires in any::<bool>(),
        include_report in any::<bool>(),
    ) {
        let contract = embedded_contract()?;
        let pub_key = SigningKey::from_bytes(&pub_seed);
        let embedded_digest = contract_digest();
        let embedded_hex = embedded_digest
            .strip_prefix("blake3:")
            .unwrap_or("")
            .to_owned();
        let artifact = ListingArtifact {
            name: "conj-shell".to_owned(),
            version: "1.0.0".to_owned(),
            digest: blake3_digest(b"conj-artifact"),
        };
        let statement = ListingStatement {
            sends: BTreeSet::from(["join".to_owned()]),
            presents: BTreeSet::from(["joined".to_owned()]),
            providers: Vec::new(),
            workflow: vec!["join".to_owned()],
        };
        let target = "x86_64-unknown-linux-gnu";
        let report_bytes = make_passing_report(
            &artifact,
            contract.version,
            contract.revision,
            &embedded_hex,
            target,
            &statement,
            true,
        )
        .map_err(|err| TestCaseError::fail(format!("report json failed: {err}")))?;

        let listing = ShellListing {
            profile: SHELL_LISTING_PROFILE.to_owned(),
            profile_version: SHELL_LISTING_PROFILE_VERSION,
            requires: if add_unknown_requires {
                vec!["future-profile-v9".to_owned()]
            } else {
                Vec::new()
            },
            artifact,
            source: ListingSource {
                location: "https://example.invalid/conj".to_owned(),
                license: "Apache-2.0".to_owned(),
            },
            targets: vec![target.to_owned()],
            contract: ListingContractPin {
                version: contract.version,
                revision: contract.revision,
                digest: embedded_digest,
            },
            statement,
            exclusions: Vec::new(),
            evidence: vec![ListingEvidence {
                kind: CONFORMANCE_REPORT_EVIDENCE.to_owned(),
                digest: blake3_digest(&report_bytes),
            }],
            extensions: BTreeMap::new(),
        };

        let bundle = publish_listing(&listing, 1, &pub_key)
            .map_err(|err| TestCaseError::fail(format!("publish_listing failed: {err}")))?;
        let signed = read_listing(&bundle.to_bytes())
            .map_err(|err| TestCaseError::fail(format!("read_listing failed: {err}")))?;

        let trusted_publishers = if trusted_pub {
            BTreeSet::from([signed.publisher.clone()])
        } else {
            BTreeSet::new()
        };
        let reports = if include_report {
            vec![report_bytes]
        } else {
            Vec::new()
        };
        let no_verifiers = BTreeSet::new();
        let observation = if has_observation {
            Some(RegistryObservation {
                registry: "reg-main".to_owned(),
                observed_at,
                listed: listed_flag,
            })
        } else {
            None
        };

        let inspection = inspect(
            &signed,
            &InspectContext {
                contract,
                trusted_publishers: &trusted_publishers,
                reports: &reports,
                trusted_verifiers: &no_verifiers,
                verifications: &[],
                observation,
                now,
                max_age_secs,
            },
        );

        let expected_standing = if trusted_pub {
            PublisherStanding::Trusted
        } else {
            PublisherStanding::Unknown
        };
        prop_assert_eq!(inspection.standing, expected_standing);

        if add_unknown_requires {
            prop_assert!(matches!(
                inspection.compatibility,
                Compatibility::Incompatible(_)
            ));
        } else {
            prop_assert_eq!(&inspection.compatibility, &Compatibility::Matches);
        }

        if include_report {
            prop_assert_eq!(
                &inspection.evidence,
                &EvidenceStanding::Passed(EvidenceBasis::SelfReported)
            );
        } else {
            prop_assert!(matches!(inspection.evidence, EvidenceStanding::Missing(_)));
        }

        let is_fresh = has_observation && now.saturating_sub(observed_at) <= max_age_secs;
        if !has_observation {
            prop_assert_eq!(inspection.freshness, Freshness::Unobserved);
            prop_assert_eq!(inspection.listed, None);
            prop_assert_eq!(&inspection.observed, &None);
        } else if is_fresh {
            prop_assert_eq!(inspection.freshness, Freshness::Fresh { observed_at });
            prop_assert_eq!(inspection.listed, Some(listed_flag));
        } else {
            prop_assert_eq!(inspection.freshness, Freshness::Stale { observed_at });
            prop_assert_eq!(inspection.listed, Some(listed_flag));
        }

        let expected_current = trusted_pub
            && !add_unknown_requires
            && include_report
            && is_fresh
            && listed_flag;
        prop_assert_eq!(inspection.shows_current_compatibility(), expected_current);
    }

    #[test]
    fn independent_verifier_upgrades_evidence_while_self_verification_is_ignored(
        pub_seed in any::<[u8; 32]>(),
        ver_seed in any::<[u8; 32]>(),
    ) {
        prop_assume!(pub_seed != ver_seed);
        let contract = embedded_contract()?;
        let pub_key = SigningKey::from_bytes(&pub_seed);
        let ver_key = SigningKey::from_bytes(&ver_seed);

        let embedded_digest = contract_digest();
        let embedded_hex = embedded_digest
            .strip_prefix("blake3:")
            .unwrap_or("")
            .to_owned();
        let artifact = ListingArtifact {
            name: "verified-shell".to_owned(),
            version: "2.0.0".to_owned(),
            digest: blake3_digest(&pub_seed),
        };
        let statement = ListingStatement {
            sends: BTreeSet::from(["join".to_owned()]),
            presents: BTreeSet::from(["joined".to_owned()]),
            providers: Vec::new(),
            workflow: vec!["join".to_owned()],
        };
        let target = "aarch64-apple-darwin";
        let report_bytes = make_passing_report(
            &artifact,
            contract.version,
            contract.revision,
            &embedded_hex,
            target,
            &statement,
            true,
        )
        .map_err(|err| TestCaseError::fail(format!("report json failed: {err}")))?;

        let listing = ShellListing {
            profile: SHELL_LISTING_PROFILE.to_owned(),
            profile_version: SHELL_LISTING_PROFILE_VERSION,
            requires: Vec::new(),
            artifact,
            source: ListingSource {
                location: "https://example.invalid/verified".to_owned(),
                license: "MIT".to_owned(),
            },
            targets: vec![target.to_owned()],
            contract: ListingContractPin {
                version: contract.version,
                revision: contract.revision,
                digest: embedded_digest,
            },
            statement,
            exclusions: Vec::new(),
            evidence: vec![ListingEvidence {
                kind: CONFORMANCE_REPORT_EVIDENCE.to_owned(),
                digest: blake3_digest(&report_bytes),
            }],
            extensions: BTreeMap::new(),
        };

        let signed_listing = read_listing(
            &publish_listing(&listing, 1, &pub_key)
                .map_err(|err| TestCaseError::fail(format!("publish_listing failed: {err}")))?
                .to_bytes(),
        )
        .map_err(|err| TestCaseError::fail(format!("read_listing failed: {err}")))?;

        let verification = ShellVerification::of_report(&listing, &report_bytes)
            .map_err(|err| TestCaseError::fail(format!("of_report failed: {err}")))?;

        // Publisher self-verifying must never upgrade to Reproduced.
        let self_ver_bundle = publish_verification(&verification, 1, &pub_key)
            .map_err(|err| TestCaseError::fail(format!("publish_verification failed: {err}")))?;
        prop_assert!(matches!(
            read_listing(&self_ver_bundle.to_bytes()),
            Err(ListingError::NotAListing)
        ));
        let self_signed_ver: SignedVerification = read_verification(&self_ver_bundle.to_bytes())
            .map_err(|err| TestCaseError::fail(format!("read_verification failed: {err}")))?;

        let reports = vec![report_bytes];
        let trusted_publishers = BTreeSet::from([signed_listing.publisher.clone()]);
        let trust_self_as_verifier = BTreeSet::from([signed_listing.publisher.clone()]);

        let self_only = inspect(
            &signed_listing,
            &InspectContext {
                contract,
                trusted_publishers: &trusted_publishers,
                reports: &reports,
                trusted_verifiers: &trust_self_as_verifier,
                verifications: &[self_signed_ver],
                observation: None,
                now: 1000,
                max_age_secs: 60,
            },
        );
        prop_assert_eq!(
            self_only.evidence,
            EvidenceStanding::Passed(EvidenceBasis::SelfReported)
        );
        prop_assert!(self_only.verified_by.is_empty());

        // Distinct trusted verifier upgrades evidence to Reproduced.
        let indep_bundle = publish_verification(&verification, 1, &ver_key)
            .map_err(|err| TestCaseError::fail(format!("publish_verification failed: {err}")))?;
        let indep_ver = read_verification(&indep_bundle.to_bytes())
            .map_err(|err| TestCaseError::fail(format!("read_verification failed: {err}")))?;
        let trusted_verifiers = BTreeSet::from([indep_ver.verifier.clone()]);

        let reproduced = inspect(
            &signed_listing,
            &InspectContext {
                contract,
                trusted_publishers: &trusted_publishers,
                reports: &reports,
                trusted_verifiers: &trusted_verifiers,
                verifications: std::slice::from_ref(&indep_ver),
                observation: None,
                now: 1000,
                max_age_secs: 60,
            },
        );
        prop_assert_eq!(
            reproduced.evidence,
            EvidenceStanding::Passed(EvidenceBasis::Reproduced)
        );
        prop_assert_eq!(
            reproduced.verified_by,
            BTreeSet::from([indep_ver.verifier])
        );
    }
}

#[test]
fn valid_listing_with_report_strategy_smoke_and_duplicate_key_rejection() {
    let contract = ShellContract::embedded();
    assert!(contract.is_ok());
    if let Ok(contract) = contract {
        let mut runner = proptest::test_runner::TestRunner::default();
        let strategy = valid_listing_with_report(contract);
        for _ in 0..4 {
            let tree = strategy.new_tree(&mut runner);
            assert!(tree.is_ok());
            if let Ok(tree) = tree {
                let (listing, report) = tree.current();
                let bytes = listing.to_bytes();
                assert!(bytes.is_ok());
                if let Ok(bytes) = bytes {
                    assert_eq!(ShellListing::parse(&bytes).ok(), Some(listing.clone()));
                }
                assert!(ShellVerification::of_report(&listing, &report).is_ok());
            }
        }
    }

    let dup_json = br#"{"profile":"id-shell-listing","profile":"id-shell-listing"}"#;
    assert!(matches!(
        ShellListing::parse(dup_json),
        Err(ListingError::Malformed(_))
    ));
}
