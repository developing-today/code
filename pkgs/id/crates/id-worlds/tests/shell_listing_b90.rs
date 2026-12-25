#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use id_worlds::shell_listing::{
    CONFORMANCE_REPORT_EVIDENCE, ListingArtifact, ListingContractPin, ListingEvidence,
    ListingSource, ListingStatement, SHELL_LISTING_CATEGORY, SHELL_LISTING_PROFILE,
    SHELL_LISTING_PROFILE_VERSION, ShellListing,
};

fn valid_listing() -> ShellListing {
    let mut sends = BTreeSet::new();
    sends.insert("chat".to_owned());
    let mut presents = BTreeSet::new();
    presents.insert("text".to_owned());

    ShellListing {
        profile: SHELL_LISTING_PROFILE.to_owned(),
        profile_version: SHELL_LISTING_PROFILE_VERSION,
        requires: Vec::new(),
        artifact: ListingArtifact {
            name: "demo-shell".to_owned(),
            version: "0.1.0".to_owned(),
            digest: format!("blake3:{}", "a".repeat(64)),
        },
        source: ListingSource {
            location: "https://example.com/demo-shell".to_owned(),
            license: "MIT".to_owned(),
        },
        targets: vec!["x86_64-unknown-linux-gnu".to_owned()],
        contract: ListingContractPin {
            version: 1,
            revision: 1,
            digest: format!("blake3:{}", "b".repeat(64)),
        },
        statement: ListingStatement {
            sends,
            presents,
            providers: vec!["local".to_owned()],
            workflow: vec!["connect".to_owned()],
        },
        exclusions: Vec::new(),
        evidence: vec![ListingEvidence {
            kind: CONFORMANCE_REPORT_EVIDENCE.to_owned(),
            digest: format!("blake3:{}", "c".repeat(64)),
        }],
        extensions: BTreeMap::new(),
    }
}

#[test]
fn shell_listing_constants_match_profile_v1() {
    assert_eq!(SHELL_LISTING_CATEGORY, "id-shell-listing-v1");
    assert_eq!(SHELL_LISTING_PROFILE, "id-shell-listing");
    assert_eq!(SHELL_LISTING_PROFILE_VERSION, 1);
    assert_eq!(CONFORMANCE_REPORT_EVIDENCE, "conformance-report");
}

#[test]
fn shell_listing_roundtrips_through_bytes_and_parse() {
    let listing = valid_listing();
    let bytes = listing.to_bytes().unwrap();
    let parsed = ShellListing::parse(&bytes).unwrap();
    assert_eq!(parsed.profile, SHELL_LISTING_PROFILE);
    assert_eq!(parsed.artifact.name, "demo-shell");
    assert_eq!(parsed.targets, vec!["x86_64-unknown-linux-gnu"]);
}

#[test]
fn shell_listing_parse_rejects_invalid_json_and_wrong_profile() {
    assert!(ShellListing::parse(b"{not-json").is_err());

    let mut bad = valid_listing();
    bad.profile = "other-profile".to_owned();
    let raw = serde_json::to_vec(&bad).unwrap();
    assert!(ShellListing::parse(&raw).is_err());
}
