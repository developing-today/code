#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};

use ed25519_dalek::SigningKey;

use super::*;

/// The fixture listing and the report it cites, as files in the repo.
fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../contract/examples/public-shell/listing")
        .join(name)
}

fn publisher() -> SigningKey {
    SigningKey::from_bytes(&[9; 32])
}

fn publisher_hex() -> String {
    id_core::hex::hex_encode(&publisher().verifying_key().to_bytes())
}

const NOW: u64 = 1_800_000_000;

fn publish_to(dir: &Path, gallery: Option<&Path>) -> (PathBuf, Value) {
    let out = dir.join("listing.bundle");
    let published = publish(&fixture("listing.json"), &publisher(), 1, &out, gallery).unwrap();
    (out, published)
}

fn inspect_with(
    bundle: &Path,
    trust: &[String],
    reports: &[PathBuf],
    gallery: Option<&Path>,
) -> (SignedListing, ListingInspection) {
    inspect_files(
        bundle,
        &Reader {
            trust_keys: trust,
            reports,
            gallery,
            ..Reader::default()
        },
        NOW,
        3_600,
    )
    .unwrap()
}

#[test]
fn a_published_listing_in_a_gallery_shows_as_currently_compatible() {
    let work = tempfile::tempdir().unwrap();
    let gallery = work.path().join("gallery");
    std::fs::create_dir_all(&gallery).unwrap();
    let (bundle, published) = publish_to(work.path(), Some(&gallery));
    assert_eq!(published["publisher"], publisher_hex());
    assert_eq!(published["name"], "shell-listing:example-shell-fixture");
    assert_eq!(published["gallery_lists"], true);

    let viewed = inspect_with(
        &bundle,
        &[publisher_hex()],
        &[fixture("report.json")],
        Some(&gallery),
    );
    assert!(viewed.1.shows_current_compatibility(), "{viewed:?}");
    let shown = inspection_json(&viewed);
    assert_eq!(shown["standing"], "trusted");
    assert_eq!(shown["compatibility"]["state"], "matches");
    assert_eq!(shown["evidence"]["state"], "passed");
    assert_eq!(shown["evidence"]["basis"], "self-reported");
    assert_eq!(shown["freshness"]["state"], "fresh");
    assert_eq!(shown["listed"], true);
    assert_eq!(shown["shows_current_compatibility"], true);
    let text = render(&viewed);
    assert!(text.contains("publisher: "), "{text}");
    assert!(text.contains("(trusted)"), "{text}");
    assert!(
        text.contains("verdict: currently compatible, on the publisher's own evidence"),
        "{text}"
    );
}

#[test]
fn a_local_file_alone_is_never_shown_as_current() {
    let work = tempfile::tempdir().unwrap();
    let (bundle, published) = publish_to(work.path(), None);
    assert_eq!(published["gallery_lists"], Value::Null);
    let viewed = inspect_with(&bundle, &[publisher_hex()], &[fixture("report.json")], None);
    assert_eq!(viewed.1.freshness, Freshness::Unobserved);
    assert!(!viewed.1.shows_current_compatibility());
    assert!(render(&viewed).contains("registry: not observed (a local file)"));
}

#[test]
fn removal_from_the_gallery_reads_as_not_listed() {
    let work = tempfile::tempdir().unwrap();
    let gallery = work.path().join("gallery");
    std::fs::create_dir_all(&gallery).unwrap();
    let (bundle, published) = publish_to(work.path(), Some(&gallery));
    let hash = published["content_hash"].as_str().unwrap().to_owned();
    open_gallery(&gallery)
        .unwrap()
        .remove(
            &hash,
            id_worlds::program_gallery_admission::ReasonClass::Policy,
            NOW,
            None,
        )
        .unwrap();
    let viewed = inspect_with(
        &bundle,
        &[publisher_hex()],
        &[fixture("report.json")],
        Some(&gallery),
    );
    assert_eq!(viewed.1.listed, Some(false));
    assert!(!viewed.1.shows_current_compatibility());
    assert!(render(&viewed).contains("registry: not listed by"));
}

#[test]
fn an_unknown_publisher_or_a_missing_report_is_said_plainly() {
    let work = tempfile::tempdir().unwrap();
    let gallery = work.path().join("gallery");
    std::fs::create_dir_all(&gallery).unwrap();
    let (bundle, _) = publish_to(work.path(), Some(&gallery));

    let unknown = inspect_with(&bundle, &[], &[fixture("report.json")], Some(&gallery));
    assert_eq!(unknown.1.standing, PublisherStanding::Unknown);
    assert!(!unknown.1.shows_current_compatibility());
    assert_eq!(inspection_json(&unknown)["standing"], "unknown");

    let unproven = inspect_with(&bundle, &[publisher_hex()], &[], Some(&gallery));
    assert!(matches!(unproven.1.evidence, EvidenceStanding::Missing(_)));
    assert!(render(&unproven).contains("evidence: missing"));
}

#[test]
fn a_listing_that_breaks_the_profile_is_never_signed() {
    let work = tempfile::tempdir().unwrap();
    let mut listing: Value =
        serde_json::from_slice(&std::fs::read(fixture("listing.json")).unwrap()).unwrap();
    listing["surprise"] = Value::Bool(true);
    let broken = work.path().join("broken.json");
    std::fs::write(&broken, serde_json::to_vec(&listing).unwrap()).unwrap();
    let out = work.path().join("broken.bundle");
    assert!(publish(&broken, &publisher(), 1, &out, None).is_err());
    assert!(!out.exists());
}

#[test]
fn bad_inputs_are_refused_before_anything_is_read_as_a_listing() {
    let work = tempfile::tempdir().unwrap();
    let (bundle, _) = publish_to(work.path(), None);
    let short_key = ["abc".to_owned()];
    let short = Reader {
        trust_keys: &short_key,
        ..Reader::default()
    };
    assert!(inspect_files(&bundle, &short, NOW, 60).is_err());
    let short_verifier = Reader {
        verifier_keys: &short_key,
        ..Reader::default()
    };
    assert!(inspect_files(&bundle, &short_verifier, NOW, 60).is_err());
    assert!(inspect_files(&fixture("listing.json"), &Reader::default(), NOW, 60).is_err());
    let absent = work.path().join("absent");
    let no_gallery = Reader {
        gallery: Some(&absent),
        ..Reader::default()
    };
    assert!(inspect_files(&bundle, &no_gallery, NOW, 60).is_err());
    let not_a_verification = [bundle.clone()];
    let listing_as_verification = Reader {
        verifications: &not_a_verification,
        ..Reader::default()
    };
    assert!(inspect_files(&bundle, &listing_as_verification, NOW, 60).is_err());
}

fn verifier() -> SigningKey {
    SigningKey::from_bytes(&[11; 32])
}

#[test]
fn an_independent_verifier_attests_and_the_reader_sees_it_reproduced() {
    let work = tempfile::tempdir().unwrap();
    let gallery = work.path().join("gallery");
    std::fs::create_dir_all(&gallery).unwrap();
    let (bundle, _) = publish_to(work.path(), Some(&gallery));
    let attestation = work.path().join("verification.bundle");
    let attested = attest(
        &bundle,
        &fixture("report.json"),
        &verifier(),
        1,
        &attestation,
        Some(&gallery),
    )
    .unwrap();
    let verifier_hex = id_core::hex::hex_encode(&verifier().verifying_key().to_bytes());
    assert_eq!(attested["verifier"], verifier_hex);
    assert_eq!(attested["gallery_lists"], true);

    let trust = [publisher_hex()];
    let reports = [fixture("report.json")];
    let verifier_keys = [verifier_hex.clone()];
    let verifications = [attestation];
    let viewed = inspect_files(
        &bundle,
        &Reader {
            trust_keys: &trust,
            reports: &reports,
            verifier_keys: &verifier_keys,
            verifications: &verifications,
            gallery: Some(&gallery),
        },
        NOW,
        3_600,
    )
    .unwrap();
    assert_eq!(
        viewed.1.evidence,
        EvidenceStanding::Passed(EvidenceBasis::Reproduced)
    );
    let shown = inspection_json(&viewed);
    assert_eq!(shown["evidence"]["basis"], "reproduced");
    assert_eq!(shown["verified_by"][0], verifier_hex);
    let text = render(&viewed);
    assert!(text.contains("evidence: passed (reproduced by "), "{text}");
    assert!(
        text.contains("verdict: currently compatible, reproduced independently"),
        "{text}"
    );

    // Without trusting the verifier, the same files read as self-reported.
    let untrusted = inspect_files(
        &bundle,
        &Reader {
            trust_keys: &trust,
            reports: &reports,
            verifications: &verifications,
            gallery: Some(&gallery),
            ..Reader::default()
        },
        NOW,
        3_600,
    )
    .unwrap();
    assert_eq!(
        untrusted.1.evidence,
        EvidenceStanding::Passed(EvidenceBasis::SelfReported)
    );
}

#[test]
fn a_verifier_cannot_attest_a_report_the_listing_does_not_cite() {
    let work = tempfile::tempdir().unwrap();
    let (bundle, _) = publish_to(work.path(), None);
    let mut report: Value =
        serde_json::from_slice(&std::fs::read(fixture("report.json")).unwrap()).unwrap();
    report["passed"] = Value::Bool(false);
    let other = work.path().join("other-report.json");
    std::fs::write(&other, serde_json::to_vec(&report).unwrap()).unwrap();
    let out = work.path().join("verification.bundle");
    assert!(attest(&bundle, &other, &verifier(), 1, &out, None).is_err());
    assert!(!out.exists());
}
