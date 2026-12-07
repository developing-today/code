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
    inspect_files(bundle, trust, reports, gallery, NOW, 3_600).unwrap()
}

#[test]
fn a_published_listing_in_a_gallery_shows_as_currently_compatible() {
    let work = tempfile::tempdir().unwrap();
    let gallery = work.path().join("gallery");
    std::fs::create_dir(&gallery).unwrap();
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
    std::fs::create_dir(&gallery).unwrap();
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
    std::fs::create_dir(&gallery).unwrap();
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
    let short = inspect_files(&bundle, &["abc".to_owned()], &[], None, NOW, 60);
    assert!(short.is_err());
    let not_a_bundle = inspect_files(&fixture("listing.json"), &[], &[], None, NOW, 60);
    assert!(not_a_bundle.is_err());
    let no_gallery = inspect_files(
        &bundle,
        &[],
        &[],
        Some(&work.path().join("absent")),
        NOW,
        60,
    );
    assert!(no_gallery.is_err());
}
