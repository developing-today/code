#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Defensive offline-replay verification and tamper-rejection tests for
//! `id_worlds::shell_listing::verification` (Refs #20320, #4408).

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramSpec, export};
use id_worlds::shell_listing::verification::{
    REPRODUCED_OUTCOME, SHELL_VERIFICATION_CATEGORY, SHELL_VERIFICATION_PROFILE,
    SHELL_VERIFICATION_PROFILE_VERSION, ShellVerification, publish_verification, read_verification,
};
use id_worlds::shell_listing::{
    CONFORMANCE_REPORT_EVIDENCE, ListingArtifact, ListingContractPin, ListingError,
    ListingEvidence, ListingSource, ListingStatement, SHELL_LISTING_PROFILE,
    SHELL_LISTING_PROFILE_VERSION, ShellListing, blake3_digest,
};

fn sample_verification() -> ShellVerification {
    ShellVerification {
        profile: SHELL_VERIFICATION_PROFILE.to_owned(),
        profile_version: SHELL_VERIFICATION_PROFILE_VERSION,
        artifact: ListingArtifact {
            name: "demo-shell".to_owned(),
            version: "1.2.3".to_owned(),
            digest: blake3_digest(b"demo-shell-artifact-bytes"),
        },
        contract: ListingContractPin {
            version: 1,
            revision: 0,
            digest: blake3_digest(b"demo-contract-bytes"),
        },
        report: blake3_digest(b"demo-conformance-report-bytes"),
        outcome: REPRODUCED_OUTCOME.to_owned(),
    }
}

fn sample_listing(artifact: ListingArtifact, contract: ListingContractPin, report_digest: String) -> ShellListing {
    ShellListing {
        profile: SHELL_LISTING_PROFILE.to_owned(),
        profile_version: SHELL_LISTING_PROFILE_VERSION,
        requires: Vec::new(),
        artifact,
        source: ListingSource {
            location: "https://example.invalid/demo-shell".to_owned(),
            license: "MIT".to_owned(),
        },
        targets: vec!["x86_64-unknown-linux-gnu".to_owned()],
        contract,
        statement: ListingStatement {
            sends: BTreeSet::new(),
            presents: BTreeSet::new(),
            providers: Vec::new(),
            workflow: Vec::new(),
        },
        exclusions: Vec::new(),
        evidence: vec![ListingEvidence {
            kind: CONFORMANCE_REPORT_EVIDENCE.to_owned(),
            digest: report_digest,
        }],
        extensions: BTreeMap::new(),
    }
}

#[test]
fn publish_and_offline_read_verification_bundle_round_trip() {
    let verifier = SigningKey::from_bytes(&[41u8; 32]);
    let doc = sample_verification();

    let bundle = publish_verification(&doc, 1, &verifier).unwrap();
    let raw = bundle.to_bytes();
    let signed = read_verification(&raw).unwrap();

    assert_eq!(signed.verification, doc);
    assert!(!signed.verifier.is_empty());
    assert!(!signed.content_hash.is_empty());
}

#[test]
fn read_verification_rejects_tampered_bundle_bytes_and_wrong_category() {
    let verifier = SigningKey::from_bytes(&[42u8; 32]);
    let doc = sample_verification();
    let bundle = publish_verification(&doc, 1, &verifier).unwrap();
    let mut raw = bundle.to_bytes();

    // Flip a byte inside the signed bundle; offline verification must fail closed.
    let mid = raw.len() / 2;
    raw[mid] ^= 0x01;
    assert!(
        read_verification(&raw).is_err(),
        "tampered signed verification bundle must be rejected offline"
    );

    // A validly signed ProgramBundle carrying a valid ShellVerification payload
    // but WITHOUT SHELL_VERIFICATION_CATEGORY must be rejected as NotAVerification.
    let wrong_cat = export(
        doc.to_bytes().unwrap(),
        ProgramSpec {
            name: "shell-verification:demo-shell",
            version: 1,
            licence: None,
            description: Some("wrong category"),
            categories: &["not-a-verification-category"],
            http_fetch_sources: &[],
            level: None,
        },
        &verifier,
    )
    .unwrap();
    let err = read_verification(&wrong_cat.to_bytes()).unwrap_err();
    assert!(
        matches!(err, ListingError::NotAVerification),
        "expected NotAVerification for wrong category, got: {err:?}"
    );
}

#[test]
fn parse_rejects_duplicate_json_keys_and_smuggled_unknown_fields() {
    let doc = sample_verification();
    let valid_json = String::from_utf8(doc.to_bytes().unwrap()).unwrap();

    // Smuggle a duplicate "outcome" key into the raw JSON object.
    let dup_json = valid_json.replacen(
        &format!("\"outcome\": \"{REPRODUCED_OUTCOME}\""),
        &format!("\"outcome\": \"failed\", \"outcome\": \"{REPRODUCED_OUTCOME}\""),
        1,
    );
    assert!(
        matches!(
            ShellVerification::parse(dup_json.as_bytes()),
            Err(ListingError::Malformed(_))
        ),
        "duplicate JSON keys must be rejected"
    );

    // Smuggle an unknown extra field into the verification JSON.
    let mut val: serde_json::Value = serde_json::from_str(&valid_json).unwrap();
    val.as_object_mut()
        .unwrap()
        .insert("forged_trust".to_owned(), serde_json::json!(true));
    let with_extra = serde_json::to_vec(&val).unwrap();
    assert!(
        matches!(
            ShellVerification::parse(&with_extra),
            Err(ListingError::Malformed(_))
        ),
        "unknown fields must be rejected by deny_unknown_fields"
    );
}

#[test]
fn parse_and_publish_reject_malformed_profile_outcome_and_digests() {
    let verifier = SigningKey::from_bytes(&[43u8; 32]);
    let base = sample_verification();

    // Unsupported profile version.
    let mut bad_ver = base.clone();
    bad_ver.profile_version = SHELL_VERIFICATION_PROFILE_VERSION + 1;
    assert!(matches!(
        ShellVerification::parse(&bad_ver.to_bytes().unwrap()),
        Err(ListingError::Malformed(_))
    ));
    assert!(matches!(
        publish_verification(&bad_ver, 1, &verifier),
        Err(ListingError::Malformed(_))
    ));

    // Non-reproduced outcome.
    let mut bad_outcome = base.clone();
    bad_outcome.outcome = "passed".to_owned();
    assert!(matches!(
        ShellVerification::parse(&bad_outcome.to_bytes().unwrap()),
        Err(ListingError::Malformed(_))
    ));
    assert!(matches!(
        publish_verification(&bad_outcome, 1, &verifier),
        Err(ListingError::Malformed(_))
    ));

    // Upper-case hex or wrong hash algorithm prefix in digest fields.
    let mut upper_digest = base.clone();
    upper_digest.report = format!("blake3:{}", "A".repeat(64));
    assert!(matches!(
        ShellVerification::parse(&upper_digest.to_bytes().unwrap()),
        Err(ListingError::Malformed(_))
    ));

    let mut wrong_algo = base.clone();
    wrong_algo.artifact.digest = format!("sha256:{}", "a".repeat(64));
    assert!(matches!(
        ShellVerification::parse(&wrong_algo.to_bytes().unwrap()),
        Err(ListingError::Malformed(_))
    ));

    // Blank artifact name or version.
    let mut blank_ver = base;
    blank_ver.artifact.version = "   ".to_owned();
    assert!(matches!(
        ShellVerification::parse(&blank_ver.to_bytes().unwrap()),
        Err(ListingError::Malformed(_))
    ));
}

#[test]
fn of_report_rejects_uncited_report_bytes() {
    let doc = sample_verification();
    let listing = sample_listing(doc.artifact.clone(), doc.contract.clone(), doc.report.clone());

    // Report bytes whose blake3 digest is not cited by listing.evidence must be refused.
    let uncited_bytes = br#"{"result":"pass","extra":"uncited"}"#;
    let err = ShellVerification::of_report(&listing, uncited_bytes).unwrap_err();
    assert!(
        matches!(err, ListingError::Malformed(_)),
        "expected Malformed for uncited report bytes, got: {err:?}"
    );
    assert_eq!(SHELL_VERIFICATION_CATEGORY, "id-shell-verification-v1");
}
