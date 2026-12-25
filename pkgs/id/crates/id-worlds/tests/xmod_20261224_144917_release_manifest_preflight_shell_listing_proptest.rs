//! Cross-module property-based tests for `release_manifest`, `release_preflight`,
//! and `shell_listing` (`id-worlds` audit run `20261224-144917`, pick #1 `[07e4a9a7e498]`).
//!
//! Covers journal format window bounds and manifest JSON serialization
//! (`release_manifest`), fail-closed release preflight verification and join
//! matching (`release_preflight`), and signed shell listing round-trips and
//! digest determinism (`shell_listing`).

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_worlds::release_manifest::{
    JournalFormatWindow, JournalOutsideWindow, check_journal_version, current_release_manifest,
};
use id_worlds::release_preflight::{UnverifiedRelease, VerifiedRelease, verify_active_release};
use id_worlds::shell_listing::{
    CONFORMANCE_REPORT_EVIDENCE, ListingArtifact, ListingContractPin, ListingEvidence,
    ListingSource, ListingStatement, SHELL_LISTING_PROFILE, SHELL_LISTING_PROFILE_VERSION,
    ShellListing, blake3_digest, contract_digest, publish_listing, read_listing,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `JournalFormatWindow::current()` satisfies `min_read <= new_journal_version <= max_write <= max_read`,
    /// `contains`/`check`/`check_journal_version` agree for every `u32`, and
    /// `current_release_manifest().to_json()` produces valid JSON naming the window.
    #[test]
    fn prop_journal_format_window_bounds_and_manifest_json(
        version in any::<u32>(),
    ) {
        let win = JournalFormatWindow::current();
        prop_assert!(win.min_read <= win.new_journal_version);
        prop_assert!(win.new_journal_version <= win.max_write);
        prop_assert!(win.max_write <= win.max_read);

        let inside = version >= win.min_read && version <= win.max_read;
        prop_assert_eq!(win.contains(version), inside);

        let check_res = win.check(version);
        let top_res = check_journal_version(version);
        prop_assert_eq!(check_res, top_res);
        if inside {
            prop_assert_eq!(check_res, Ok(()));
        } else {
            prop_assert_eq!(
                check_res,
                Err(JournalOutsideWindow {
                    version,
                    window: win,
                })
            );
        }

        let manifest = current_release_manifest();
        prop_assert_eq!(manifest.journal_format, win);
        let json = manifest
            .to_json()
            .map_err(|err| TestCaseError::fail(format!("to_json failed: {err}")))?;
        let parsed: serde_json::Value = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("JSON parse failed: {err}")))?;
        prop_assert_eq!(
            parsed["journal_format"]["min_read"].as_u64(),
            Some(u64::from(win.min_read))
        );
        prop_assert_eq!(
            parsed["journal_format"]["max_read"].as_u64(),
            Some(u64::from(win.max_read))
        );
    }

    /// `verify_active_release` fails closed when provenance is absent, and
    /// `VerifiedRelease` matching helpers require exact equality on all fields.
    #[test]
    fn prop_release_preflight_missing_provenance_and_verified_matching(
        module_hash in "[0-9a-f]{16,64}",
        other_hash in "[0-9a-f]{16,64}",
        release_id in "[0-9a-f]{16,64}",
        publisher in "[0-9a-f]{64}",
        other_publisher in "[0-9a-f]{64}",
    ) {
        let missing = verify_active_release(&module_hash, None);
        prop_assert!(matches!(missing, Err(UnverifiedRelease(_))), "expected Err(UnverifiedRelease)");
        if let Err(err) = missing {
            prop_assert!(!err.reason().is_empty());
        }

        let verified = VerifiedRelease {
            module_hash: module_hash.clone(),
            release_identity: release_id.clone(),
            publisher: publisher.clone(),
        };
        prop_assert!(verified.matches_join(&module_hash, &release_id));
        prop_assert_eq!(
            verified.matches_join(&other_hash, &release_id),
            other_hash == module_hash
        );
        prop_assert!(verified.is_published_by(&publisher));
        prop_assert_eq!(
            verified.is_published_by(&other_publisher),
            other_publisher == publisher
        );
    }

    /// `ShellListing` serializes and parses losslessly, `publish_listing` +
    /// `read_listing` round-trips through a signed `ProgramBundle`, and
    /// `blake3_digest` / `contract_digest` emit deterministic `blake3:` digests.
    #[test]
    fn prop_shell_listing_publish_read_roundtrip_and_digest(
        key_seed in any::<[u8; 32]>(),
        artifact_name in "[a-z][a-z0-9-]{1,16}",
        artifact_ver in "[0-9]{1,2}\\.[0-9]{1,2}\\.[0-9]{1,2}",
        artifact_bytes in prop::collection::vec(any::<u8>(), 1..64),
        report_bytes in prop::collection::vec(any::<u8>(), 1..64),
        bundle_version in 1u64..100,
    ) {
        let art_digest = blake3_digest(&artifact_bytes);
        let rep_digest = blake3_digest(&report_bytes);
        let c_digest = contract_digest();
        prop_assert!(art_digest.starts_with("blake3:"));
        prop_assert_eq!(art_digest.len(), "blake3:".len() + 64);
        prop_assert_eq!(&art_digest, &blake3_digest(&artifact_bytes));
        prop_assert!(c_digest.starts_with("blake3:"));

        let listing = ShellListing {
            profile: SHELL_LISTING_PROFILE.to_owned(),
            profile_version: SHELL_LISTING_PROFILE_VERSION,
            requires: Vec::new(),
            artifact: ListingArtifact {
                name: artifact_name,
                version: artifact_ver,
                digest: art_digest,
            },
            source: ListingSource {
                location: "https://example.invalid/shell".to_owned(),
                license: "MIT".to_owned(),
            },
            targets: vec!["x86_64-unknown-linux-gnu".to_owned()],
            contract: ListingContractPin {
                version: 1,
                revision: 1,
                digest: c_digest,
            },
            statement: ListingStatement {
                sends: BTreeSet::from(["input".to_owned()]),
                presents: BTreeSet::from(["frame".to_owned()]),
                providers: Vec::new(),
                workflow: vec!["input".to_owned()],
            },
            exclusions: Vec::new(),
            evidence: vec![ListingEvidence {
                kind: CONFORMANCE_REPORT_EVIDENCE.to_owned(),
                digest: rep_digest,
            }],
            extensions: BTreeMap::new(),
        };

        let raw_bytes = listing
            .to_bytes()
            .map_err(|err| TestCaseError::fail(format!("to_bytes failed: {err}")))?;
        let reparsed = ShellListing::parse(&raw_bytes)
            .map_err(|err| TestCaseError::fail(format!("parse failed: {err}")))?;
        prop_assert_eq!(&reparsed, &listing);

        let publisher = SigningKey::from_bytes(&key_seed);
        let bundle = publish_listing(&listing, bundle_version, &publisher)
            .map_err(|err| TestCaseError::fail(format!("publish_listing failed: {err}")))?;
        let encoded = bundle
            .encode()
            .map_err(|err| TestCaseError::fail(format!("bundle encode failed: {err}")))?;
        let signed = read_listing(&encoded)
            .map_err(|err| TestCaseError::fail(format!("read_listing failed: {err}")))?;
        prop_assert_eq!(&signed.listing, &listing);
    }
}
