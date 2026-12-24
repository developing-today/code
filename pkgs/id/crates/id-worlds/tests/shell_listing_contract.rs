#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_worlds::shell_listing::{
    CONFORMANCE_REPORT_EVIDENCE, ListingArtifact, ListingContractPin, ListingEvidence,
    ListingSource, ListingStatement, SHELL_LISTING_PROFILE, SHELL_LISTING_PROFILE_VERSION,
    ShellListing, blake3_digest, contract_digest, publish_listing, read_listing,
};

#[test]
fn shell_listing_bytes_round_trip_and_signed_bundle_verification() {
    let contract_hash = contract_digest();
    assert!(contract_hash.starts_with("blake3:"));
    let report_digest = blake3_digest(b"report-payload");
    assert!(report_digest.starts_with("blake3:"));

    let listing = ShellListing {
        profile: SHELL_LISTING_PROFILE.to_owned(),
        profile_version: SHELL_LISTING_PROFILE_VERSION,
        requires: Vec::new(),
        artifact: ListingArtifact {
            name: "acme-shell".to_owned(),
            version: "0.1.0".to_owned(),
            digest: blake3_digest(b"binary"),
        },
        source: ListingSource {
            location: "https://example.com/acme-shell".to_owned(),
            license: "MIT".to_owned(),
        },
        targets: vec!["x86_64-unknown-linux-gnu".to_owned()],
        contract: ListingContractPin {
            version: 1,
            revision: 1,
            digest: contract_hash,
        },
        statement: ListingStatement {
            sends: BTreeSet::from(["chat".to_owned()]),
            presents: BTreeSet::from(["view".to_owned()]),
            providers: Vec::new(),
            workflow: vec!["chat".to_owned()],
        },
        exclusions: Vec::new(),
        evidence: vec![ListingEvidence {
            kind: CONFORMANCE_REPORT_EVIDENCE.to_owned(),
            digest: report_digest,
        }],
        extensions: BTreeMap::new(),
    };

    let bytes = listing.to_bytes().unwrap();
    let parsed = ShellListing::parse(&bytes).unwrap();
    assert_eq!(parsed, listing);

    let key = SigningKey::from_bytes(&[21u8; 32]);
    let bundle = publish_listing(&listing, 1, &key).unwrap();
    let signed = read_listing(&bundle.to_bytes()).unwrap();
    assert_eq!(signed.version, 1);
    assert_eq!(signed.listing, listing);
}
