//! Independent verifications (#20320): only a trusted verifier other
//! than the publisher, covering every cited report, upgrades the basis.

use super::*;

fn verifier() -> SigningKey {
    SigningKey::from_bytes(&[11; 32])
}

fn verifier_hex() -> String {
    crate::world_session::encode_hex(&verifier().verifying_key().to_bytes())
}

/// A verification of the fixture's report, signed by `key` and read back
/// from its bundle as a reader would.
fn verified_by(key: &SigningKey, verification: &ShellVerification) -> SignedVerification {
    read_verification(
        &publish_verification(verification, 1, key)
            .unwrap()
            .to_bytes(),
    )
    .unwrap()
}

fn reproduction() -> ShellVerification {
    ShellVerification::of_report(&listing(), REPORT.as_bytes()).unwrap()
}

fn inspect_with(
    listing: &ShellListing,
    reports: &[Vec<u8>],
    trusted_verifiers: &BTreeSet<String>,
    verifications: &[SignedVerification],
) -> ListingInspection {
    let contract = ShellContract::embedded().unwrap();
    let trusted = trusted();
    let mut context = reader(
        contract,
        &trusted,
        reports,
        Some(observed("registry-a", true)),
    );
    context.trusted_verifiers = trusted_verifiers;
    context.verifications = verifications;
    inspect(&signed(listing), &context)
}

#[test]
fn a_trusted_verifiers_reproduction_is_independent_evidence() {
    let verifications = [verified_by(&verifier(), &reproduction())];
    let trusting = BTreeSet::from([verifier_hex()]);
    let inspection = inspect_with(&listing(), &report_bytes(), &trusting, &verifications);
    assert_eq!(
        inspection.evidence,
        EvidenceStanding::Passed(EvidenceBasis::Reproduced)
    );
    assert_eq!(inspection.verified_by, trusting);
    assert!(inspection.shows_current_compatibility());
}

#[test]
fn an_untrusted_verifier_leaves_the_report_self_reported() {
    let verifications = [verified_by(&verifier(), &reproduction())];
    let inspection = inspect_with(
        &listing(),
        &report_bytes(),
        &BTreeSet::new(),
        &verifications,
    );
    assert_eq!(
        inspection.evidence,
        EvidenceStanding::Passed(EvidenceBasis::SelfReported)
    );
    assert!(inspection.verified_by.is_empty());
}

#[test]
fn the_publisher_cannot_verify_its_own_listing() {
    let verifications = [verified_by(&publisher(), &reproduction())];
    let trusting = BTreeSet::from([publisher_hex()]);
    let inspection = inspect_with(&listing(), &report_bytes(), &trusting, &verifications);
    assert_eq!(
        inspection.evidence,
        EvidenceStanding::Passed(EvidenceBasis::SelfReported)
    );
    assert!(inspection.verified_by.is_empty());
}

#[test]
fn a_verification_of_something_else_does_not_count() {
    let trusting = BTreeSet::from([verifier_hex()]);
    let mut other_artifact = reproduction();
    other_artifact.artifact.digest = format!("blake3:{}", "b".repeat(64));
    let mut other_report = reproduction();
    other_report.report = format!("blake3:{}", "c".repeat(64));
    let mut other_contract = reproduction();
    other_contract.contract.revision += 1;
    for verification in [other_artifact, other_report, other_contract] {
        let verifications = [verified_by(&verifier(), &verification)];
        let inspection = inspect_with(&listing(), &report_bytes(), &trusting, &verifications);
        assert_eq!(
            inspection.evidence,
            EvidenceStanding::Passed(EvidenceBasis::SelfReported),
            "{verification:?}"
        );
    }
}

#[test]
fn a_verification_never_rescues_failing_or_missing_evidence() {
    let verifications = [verified_by(&verifier(), &reproduction())];
    let trusting = BTreeSet::from([verifier_hex()]);
    let missing = inspect_with(&listing(), &[], &trusting, &verifications);
    assert!(matches!(missing.evidence, EvidenceStanding::Missing(_)));
    assert!(missing.verified_by.is_empty());
    assert!(!missing.shows_current_compatibility());

    let failed = edited_report(|report| report["passed"] = Value::Bool(false));
    let cited = citing(listing(), &failed);
    let mut attested = reproduction();
    attested.report = blake3_digest(&failed);
    let verifications = [verified_by(&verifier(), &attested)];
    let mismatch = inspect_with(&cited, &[failed], &trusting, &verifications);
    assert!(matches!(mismatch.evidence, EvidenceStanding::Mismatch(_)));
    assert!(mismatch.verified_by.is_empty());
}

#[test]
fn a_verifier_attests_only_a_report_the_listing_cites_and_that_matches() {
    let other = edited_report(|report| report["kit"]["note"] = Value::from("another run"));
    assert!(ShellVerification::of_report(&listing(), &other).is_err());
    let failed = edited_report(|report| report["passed"] = Value::Bool(false));
    assert!(ShellVerification::of_report(&citing(listing(), &failed), &failed).is_err());
}

#[test]
fn verification_documents_and_bundles_are_strict() {
    let bytes = reproduction().to_bytes().unwrap();
    assert_eq!(ShellVerification::parse(&bytes).unwrap(), reproduction());
    let mut value: Value = serde_json::from_slice(&bytes).unwrap();
    value["outcome"] = Value::from("observed");
    assert!(ShellVerification::parse(&serde_json::to_vec(&value).unwrap()).is_err());
    let mut value: Value = serde_json::from_slice(&bytes).unwrap();
    value["extra"] = Value::Bool(true);
    assert!(ShellVerification::parse(&serde_json::to_vec(&value).unwrap()).is_err());

    let listing_bundle = publish_listing(&listing(), 1, &publisher())
        .unwrap()
        .to_bytes();
    assert!(matches!(
        read_verification(&listing_bundle),
        Err(ListingError::NotAVerification)
    ));
    let verification_bundle = publish_verification(&reproduction(), 1, &verifier())
        .unwrap()
        .to_bytes();
    assert!(matches!(
        read_listing(&verification_bundle),
        Err(ListingError::NotAListing)
    ));
}

/// The verification profile's JSON Schema.
const VERIFICATION_SCHEMA: &str =
    include_str!("../../../../../contract/shell-verification.v1.schema.json");

#[test]
fn the_verification_schema_names_exactly_the_profile_fields() {
    let schema: Value = serde_json::from_str(VERIFICATION_SCHEMA).unwrap();
    assert_eq!(schema["additionalProperties"], Value::Bool(false));
    let keys = |value: &Value| {
        value
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect::<BTreeSet<_>>()
    };
    let document = serde_json::to_value(reproduction()).unwrap();
    assert_eq!(keys(&schema["properties"]), keys(&document));
    let required = schema["required"]
        .as_array()
        .unwrap()
        .iter()
        .map(|field| field.as_str().unwrap().to_owned())
        .collect::<BTreeSet<_>>();
    assert_eq!(required, keys(&document));
    assert_eq!(
        schema["properties"]["profile"]["const"],
        SHELL_VERIFICATION_PROFILE
    );
    assert_eq!(schema["properties"]["outcome"]["const"], REPRODUCED_OUTCOME);
}
