#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use serde_json::Value;

use super::*;
use crate::program_bundle::{ProgramSpec, export};
use crate::program_registry::{AdmitAll, AdmitAuthors, Registry, sign_unpublish};

/// The fixture listing for the public-shell example artifact.
const LISTING: &str =
    include_str!("../../../../contract/examples/public-shell/listing/listing.json");
/// The strict-public report `id world contract --check-suite` made for
/// the example suite, which the fixture listing cites by digest.
const REPORT: &str = include_str!("../../../../contract/examples/public-shell/listing/report.json");
/// The listing profile's JSON Schema.
const SCHEMA: &str = include_str!("../../../../contract/shell-listing.v1.schema.json");

const NOW: u64 = 1_800_000_000;
const MAX_AGE: u64 = 3_600;

fn publisher() -> SigningKey {
    SigningKey::from_bytes(&[9; 32])
}

fn publisher_hex() -> String {
    crate::world_session::encode_hex(&publisher().verifying_key().to_bytes())
}

fn listing() -> ShellListing {
    ShellListing::parse(LISTING.as_bytes()).unwrap()
}

fn signed(listing: &ShellListing) -> SignedListing {
    read_listing(
        &publish_listing(listing, 1, &publisher())
            .unwrap()
            .to_bytes(),
    )
    .unwrap()
}

fn observed(registry: &str, listed: bool) -> RegistryObservation {
    RegistryObservation {
        registry: registry.to_owned(),
        observed_at: NOW - 60,
        listed,
    }
}

fn reader<'a>(
    contract: &'a ShellContract,
    trusted: &'a BTreeSet<String>,
    reports: &'a [Vec<u8>],
    observation: Option<RegistryObservation>,
) -> InspectContext<'a> {
    InspectContext {
        contract,
        trusted_publishers: trusted,
        reports,
        trusted_verifiers: &NO_VERIFIERS,
        verifications: &[],
        observation,
        now: NOW,
        max_age_secs: MAX_AGE,
    }
}

/// A reader that trusts no verifier.
static NO_VERIFIERS: BTreeSet<String> = BTreeSet::new();

fn trusted() -> BTreeSet<String> {
    BTreeSet::from([publisher_hex()])
}

fn report_bytes() -> Vec<Vec<u8>> {
    vec![REPORT.as_bytes().to_vec()]
}

fn inspect_fixture(listing: &ShellListing, reports: &[Vec<u8>]) -> ListingInspection {
    let contract = ShellContract::embedded().unwrap();
    let trusted = trusted();
    inspect(
        &signed(listing),
        &reader(
            contract,
            &trusted,
            reports,
            Some(observed("registry-a", true)),
        ),
    )
}

/// Re-cite `report` as the listing's only evidence.
fn citing(mut listing: ShellListing, report: &[u8]) -> ShellListing {
    listing.evidence = vec![ListingEvidence {
        kind: CONFORMANCE_REPORT_EVIDENCE.to_owned(),
        digest: blake3_digest(report),
    }];
    listing
}

fn edited_report(edit: impl FnOnce(&mut Value)) -> Vec<u8> {
    let mut report: Value = serde_json::from_str(REPORT).unwrap();
    edit(&mut report);
    serde_json::to_vec_pretty(&report).unwrap()
}

#[test]
fn the_fixture_listing_is_bound_to_the_fixture_report_and_the_embedded_contract() {
    let listing = listing();
    assert_eq!(listing.evidence[0].digest, blake3_digest(REPORT.as_bytes()));
    assert_eq!(listing.contract.digest, contract_digest());

    let inspection = inspect_fixture(&listing, &report_bytes());
    assert_eq!(inspection.standing, PublisherStanding::Trusted);
    assert_eq!(inspection.compatibility, Compatibility::Matches);
    assert_eq!(
        inspection.evidence,
        EvidenceStanding::Passed(EvidenceBasis::SelfReported)
    );
    assert_eq!(
        inspection.freshness,
        Freshness::Fresh {
            observed_at: NOW - 60
        }
    );
    assert!(inspection.shows_current_compatibility());
}

#[test]
fn a_listing_round_trips_through_its_bundle_unchanged() {
    let listing = listing();
    let signed = signed(&listing);
    assert_eq!(signed.listing, listing);
    assert_eq!(signed.publisher, publisher_hex());
    assert_eq!(signed.version, 1);
    assert_eq!(
        ShellListing::parse(&listing.to_bytes().unwrap()).unwrap(),
        listing
    );
}

#[test]
fn a_local_file_and_two_independent_registries_give_the_same_reading() {
    let listing = listing();
    let bundle = publish_listing(&listing, 1, &publisher()).unwrap();
    let bytes = bundle.to_bytes();
    let content_hash = bundle.manifest().content_hash.clone();

    let mut open = Registry::in_memory(AdmitAll);
    let mut curated = Registry::in_memory(AdmitAuthors::new([publisher().verifying_key()]));
    open.publish(&bytes).unwrap();
    curated.publish(&bytes).unwrap();

    let local = read_listing(&bytes).unwrap();
    let from_open = read_listing(&open.fetch(&content_hash).unwrap()).unwrap();
    let from_curated = read_listing(&curated.fetch(&content_hash).unwrap()).unwrap();
    assert_eq!(from_open, local);
    assert_eq!(from_curated, local);

    let contract = ShellContract::embedded().unwrap();
    let trusted = trusted();
    let reports = report_bytes();
    let semantics = |inspection: ListingInspection| {
        let current = inspection.shows_current_compatibility();
        (
            inspection.standing,
            inspection.compatibility,
            inspection.evidence,
            inspection.freshness,
            inspection.listed,
            current,
        )
    };
    let on_open = inspect(
        &from_open,
        &reader(contract, &trusted, &reports, Some(observed("open", true))),
    );
    let on_curated = inspect(
        &from_curated,
        &reader(
            contract,
            &trusted,
            &reports,
            Some(observed("curated", true)),
        ),
    );
    assert_eq!(on_open.observed, Some(("open".to_owned(), NOW - 60)));
    assert_eq!(semantics(on_open.clone()), semantics(on_curated));
    assert!(on_open.shows_current_compatibility());

    // A local file is attributable and its evidence checks out, but it
    // was never observed on a registry, so it claims nothing current.
    let offline = inspect(&local, &reader(contract, &trusted, &reports, None));
    assert_eq!(offline.freshness, Freshness::Unobserved);
    assert_eq!(offline.listed, None);
    assert_eq!(offline.compatibility, Compatibility::Matches);
    assert!(!offline.shows_current_compatibility());
}

#[test]
fn delisting_on_one_registry_leaves_the_other_and_the_local_copy() {
    let listing = listing();
    let bundle = publish_listing(&listing, 1, &publisher()).unwrap();
    let bytes = bundle.to_bytes();
    let content_hash = bundle.manifest().content_hash.clone();
    let mut first = Registry::in_memory(AdmitAll);
    let mut second = Registry::in_memory(AdmitAll);
    first.publish(&bytes).unwrap();
    second.publish(&bytes).unwrap();

    first
        .unpublish(&content_hash, &sign_unpublish(&content_hash, &publisher()))
        .unwrap();
    assert!(first.fetch(&content_hash).is_none());

    let local = read_listing(&bytes).unwrap();
    let contract = ShellContract::embedded().unwrap();
    let trusted = trusted();
    let reports = report_bytes();
    let on_first = inspect(
        &local,
        &reader(
            contract,
            &trusted,
            &reports,
            Some(observed("first", first.get(&content_hash).is_some())),
        ),
    );
    let on_second = inspect(
        &local,
        &reader(
            contract,
            &trusted,
            &reports,
            Some(observed("second", second.get(&content_hash).is_some())),
        ),
    );
    assert_eq!(on_first.listed, Some(false));
    assert!(!on_first.shows_current_compatibility());
    assert!(on_second.shows_current_compatibility());
    // The local copy still reads: delisting is discovery, not revocation.
    assert_eq!(local.listing, listing);
}

#[test]
fn a_stale_observation_is_not_current() {
    let contract = ShellContract::embedded().unwrap();
    let trusted = trusted();
    let reports = report_bytes();
    let inspection = inspect(
        &signed(&listing()),
        &reader(
            contract,
            &trusted,
            &reports,
            Some(RegistryObservation {
                registry: "mirror".to_owned(),
                observed_at: NOW - MAX_AGE - 1,
                listed: true,
            }),
        ),
    );
    assert_eq!(
        inspection.freshness,
        Freshness::Stale {
            observed_at: NOW - MAX_AGE - 1
        }
    );
    assert!(!inspection.shows_current_compatibility());
}

#[test]
fn an_unknown_publisher_is_attributable_but_not_shown_as_compatible() {
    let contract = ShellContract::embedded().unwrap();
    let nobody = BTreeSet::new();
    let reports = report_bytes();
    let inspection = inspect(
        &signed(&listing()),
        &reader(
            contract,
            &nobody,
            &reports,
            Some(observed("registry-a", true)),
        ),
    );
    assert_eq!(inspection.standing, PublisherStanding::Unknown);
    assert_eq!(inspection.publisher, publisher_hex());
    assert!(!inspection.shows_current_compatibility());
}

#[test]
fn incompatible_contract_pins_fail_closed() {
    let mut older = listing();
    older.contract.revision -= 1;
    let inspection = inspect_fixture(&older, &report_bytes());
    assert!(matches!(
        &inspection.compatibility,
        Compatibility::Incompatible(_)
    ));
    // The report pins the real revision, so it no longer backs the listing either.
    assert!(matches!(
        &inspection.evidence,
        EvidenceStanding::Mismatch(_)
    ));
    assert!(!inspection.shows_current_compatibility());

    let mut other = listing();
    other.contract.digest = format!("blake3:{}", "0".repeat(64));
    assert!(matches!(
        inspect_fixture(&other, &report_bytes()).compatibility,
        Compatibility::Incompatible(_)
    ));
}

#[test]
fn an_unsupported_required_profile_fails_closed_and_extensions_grant_nothing() {
    let mut requiring = listing();
    requiring.requires = vec!["id-shell-listing-hardware".to_owned()];
    let inspection = inspect_fixture(&requiring, &report_bytes());
    assert!(matches!(
        &inspection.compatibility,
        Compatibility::Incompatible(why) if why.contains("id-shell-listing-hardware")
    ));
    assert!(!inspection.shows_current_compatibility());

    let mut extended = listing();
    extended.extensions.insert(
        "example.org/screenshots".to_owned(),
        serde_json::json!(["a.png"]),
    );
    let signed_extended = signed(&extended);
    assert_eq!(signed_extended.listing.extensions, extended.extensions);
    let plain = inspect_fixture(&listing(), &report_bytes());
    let with_extension = inspect_fixture(&extended, &report_bytes());
    assert_eq!(with_extension, plain);
}

#[test]
fn another_profile_version_or_an_unknown_field_is_refused() {
    let mut document: Value = serde_json::from_str(LISTING).unwrap();
    document["profile_version"] = Value::from(2);
    assert!(matches!(
        ShellListing::parse(&serde_json::to_vec(&document).unwrap()),
        Err(ListingError::Malformed(why)) if why.contains("version 2")
    ));

    let mut document: Value = serde_json::from_str(LISTING).unwrap();
    document["verified"] = Value::Bool(true);
    assert!(ShellListing::parse(&serde_json::to_vec(&document).unwrap()).is_err());

    let mut document: Value = serde_json::from_str(LISTING).unwrap();
    document["artifact"]["digest"] = Value::from("sha256:abc");
    assert!(ShellListing::parse(&serde_json::to_vec(&document).unwrap()).is_err());

    let mut document: Value = serde_json::from_str(LISTING).unwrap();
    document["evidence"] = Value::Array(Vec::new());
    assert!(ShellListing::parse(&serde_json::to_vec(&document).unwrap()).is_err());
}

#[test]
fn corrupt_or_missing_evidence_is_not_shown_as_verified() {
    // The cited report is not among those fetched, or its bytes changed.
    let mut tampered = REPORT.as_bytes().to_vec();
    tampered.push(b' ');
    let missing = inspect_fixture(&listing(), &[tampered]);
    assert!(matches!(&missing.evidence, EvidenceStanding::Missing(_)));
    assert!(!missing.shows_current_compatibility());
    assert!(matches!(
        inspect_fixture(&listing(), &[]).evidence,
        EvidenceStanding::Missing(_)
    ));

    // The cited bytes are not a conformance report.
    let garbage = b"not a report".to_vec();
    let corrupt = inspect_fixture(&citing(listing(), &garbage), &[garbage]);
    assert!(matches!(&corrupt.evidence, EvidenceStanding::Corrupt(_)));
    assert!(!corrupt.shows_current_compatibility());
}

#[test]
fn a_changed_artifact_with_the_old_report_is_not_shown_as_verified() {
    let mut rebuilt = listing();
    rebuilt.artifact.digest = format!("blake3:{}", "b".repeat(64));
    let inspection = inspect_fixture(&rebuilt, &report_bytes());
    assert!(matches!(
        &inspection.evidence,
        EvidenceStanding::Mismatch(why) if why.contains("another artifact")
    ));
    assert!(!inspection.shows_current_compatibility());
}

#[test]
fn a_failed_or_differently_scoped_report_does_not_back_the_listing() {
    let failed = edited_report(|report| report["passed"] = Value::Bool(false));
    let inspection = inspect_fixture(&citing(listing(), &failed), &[failed]);
    assert!(matches!(
        &inspection.evidence,
        EvidenceStanding::Mismatch(_)
    ));

    let legacy = edited_report(|report| report["profile"] = Value::from("legacy"));
    let inspection = inspect_fixture(&citing(listing(), &legacy), &[legacy]);
    assert!(matches!(
        &inspection.evidence,
        EvidenceStanding::Mismatch(_)
    ));

    let mut wider = listing();
    wider.statement.sends.insert("admin".to_owned());
    let inspection = inspect_fixture(&wider, &report_bytes());
    assert!(matches!(
        &inspection.evidence,
        EvidenceStanding::Mismatch(why) if why.contains("statement")
    ));

    let mut elsewhere = listing();
    elsewhere.targets = vec!["aarch64-apple-darwin".to_owned()];
    let inspection = inspect_fixture(&elsewhere, &report_bytes());
    assert!(matches!(
        &inspection.evidence,
        EvidenceStanding::Mismatch(why) if why.contains("target")
    ));
}

#[test]
fn a_program_bundle_is_not_a_listing() {
    let program = export(
        b"\0asm\x01\0\0\0 a world module".to_vec(),
        ProgramSpec {
            name: "counter",
            version: 1,
            licence: None,
            description: None,
            categories: &[],
            http_fetch_sources: &[],
            level: None,
        },
        &publisher(),
    )
    .unwrap();
    assert!(matches!(
        read_listing(&program.to_bytes()),
        Err(ListingError::NotAListing)
    ));
}

#[test]
fn the_schema_names_exactly_the_profile_fields() {
    let schema: Value = serde_json::from_str(SCHEMA).unwrap();
    assert_eq!(schema["additionalProperties"], Value::Bool(false));
    let properties = schema["properties"]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect::<BTreeSet<_>>();
    let fields = serde_json::to_value({
        let mut listing = listing();
        listing.requires = vec!["x".to_owned()];
        listing.extensions.insert("x".to_owned(), Value::Bool(true));
        listing
    })
    .unwrap()
    .as_object()
    .unwrap()
    .keys()
    .cloned()
    .collect::<BTreeSet<_>>();
    assert_eq!(properties, fields);
    let required = schema["required"]
        .as_array()
        .unwrap()
        .iter()
        .map(|field| field.as_str().unwrap().to_owned())
        .collect::<BTreeSet<_>>();
    let fixture: Value = serde_json::from_str(LISTING).unwrap();
    for field in &required {
        assert!(fixture.get(field).is_some(), "fixture lacks {field}");
    }
    assert_eq!(
        schema["properties"]["profile"]["const"],
        SHELL_LISTING_PROFILE
    );
    assert_eq!(
        schema["properties"]["profile_version"]["const"],
        SHELL_LISTING_PROFILE_VERSION
    );
}

mod verification;

mod property_tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn blake3_digest_format_and_strict_hex_validation(bytes in proptest::collection::vec(any::<u8>(), 0..=256)) {
            let digest = blake3_digest(&bytes);
            prop_assert!(digest.starts_with("blake3:"));
            prop_assert_eq!(digest.len(), 7 + 64);
            prop_assert!(is_blake3_digest(&digest));

            // Truncated or extended digests are always rejected.
            prop_assert!(!is_blake3_digest(&digest[..digest.len() - 1]));
            let extended = format!("{digest}0");
            prop_assert!(!is_blake3_digest(&extended));

            // Any uppercase hex letter in the digest is rejected.
            let upper = format!("blake3:{}", digest["blake3:".len()..].to_ascii_uppercase());
            if upper != digest {
                prop_assert!(!is_blake3_digest(&upper));
            }
        }

        #[test]
        fn requires_always_fails_closed_for_compatibility(req in "[a-z0-9._:/-]{1,32}") {
            let mut l = listing();
            l.requires = vec![req];
            let inspection = inspect_fixture(&l, &report_bytes());
            prop_assert!(matches!(inspection.compatibility, Compatibility::Incompatible(_)));
            prop_assert!(!inspection.shows_current_compatibility());
        }

        #[test]
        fn freshness_threshold_and_compatibility_gate_invariants(
            now in any::<u64>(),
            observed_at in any::<u64>(),
            max_age_secs in any::<u64>(),
            listed in any::<bool>(),
        ) {
            let contract = ShellContract::embedded().unwrap();
            let trusted_pubs = trusted();
            let reports = report_bytes();
            let signed_listing = signed(&listing());

            let ctx = InspectContext {
                contract,
                trusted_publishers: &trusted_pubs,
                reports: &reports,
                trusted_verifiers: &NO_VERIFIERS,
                verifications: &[],
                observation: Some(RegistryObservation {
                    registry: "registry-prop".to_owned(),
                    observed_at,
                    listed,
                }),
                now,
                max_age_secs,
            };

            let inspection = inspect(&signed_listing, &ctx);
            let expected_fresh = now.saturating_sub(observed_at) <= max_age_secs;
            if expected_fresh {
                prop_assert_eq!(inspection.freshness, Freshness::Fresh { observed_at });
            } else {
                prop_assert_eq!(inspection.freshness, Freshness::Stale { observed_at });
            }
            prop_assert_eq!(inspection.listed, Some(listed));
            prop_assert_eq!(inspection.shows_current_compatibility(), expected_fresh && listed);
        }

        #[test]
        fn same_statement_is_set_invariant_and_list_order_sensitive(
            sends in proptest::collection::btree_set("[a-z_]{1,12}", 1..=6),
            presents in proptest::collection::btree_set("[a-z_]{1,12}", 1..=6),
            providers in proptest::collection::vec("[a-z.]{1,12}", 0..=4),
            w0 in "[a-z_]{1,10}",
            w1 in "[a-z_]{1,10}",
        ) {
            let stmt = ListingStatement {
                sends: sends.clone(),
                presents: presents.clone(),
                providers: providers.clone(),
                workflow: vec![w0.clone(), w1.clone()],
            };
            let listed_json = serde_json::to_value(&stmt).unwrap();

            // Reversing set fields (`sends`, `presents`) must still match.
            let mut rev_sends: Vec<String> = sends.into_iter().collect();
            rev_sends.reverse();
            let mut rev_presents: Vec<String> = presents.into_iter().collect();
            rev_presents.reverse();
            let permuted = serde_json::json!({
                "sends": rev_sends,
                "presents": rev_presents,
                "providers": providers,
                "workflow": [w0, w1],
            });
            prop_assert!(same_statement(&permuted, &listed_json));

            // Swapping two distinct workflow entries must fail equality.
            if w0 != w1 {
                let swapped = serde_json::json!({
                    "sends": listed_json["sends"],
                    "presents": listed_json["presents"],
                    "providers": listed_json["providers"],
                    "workflow": [w1, w0],
                });
                prop_assert!(!same_statement(&swapped, &listed_json));
            }
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(32))]

        #[test]
        fn listing_bundle_round_trip_preserves_fields(
            name in "[a-z][a-z0-9-]{0,20}",
            version in "[0-9]{1,2}\\.[0-9]{1,2}\\.[0-9]{1,2}",
            license in "(MIT|Apache-2\\.0|BSD-3-Clause)",
            bundle_version in 1u64..=10_000,
        ) {
            let mut l = listing();
            l.artifact.name = name;
            l.artifact.version = version;
            l.source.license = license;

            let json_bytes = l.to_bytes().unwrap();
            let parsed = ShellListing::parse(&json_bytes).unwrap();
            prop_assert_eq!(&parsed, &l);

            let bundle = publish_listing(&l, bundle_version, &publisher()).unwrap();
            let decoded = read_listing(&bundle.to_bytes()).unwrap();
            prop_assert_eq!(decoded.listing, l);
            prop_assert_eq!(decoded.version, bundle_version);
            prop_assert_eq!(decoded.publisher, publisher_hex());
        }
    }
}
