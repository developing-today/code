//! Cross-module property-based integration tests coupling `program_gallery`,
//! `program_gallery_admission`, and `program_gallery_operator` (`Refs #20785`).
//!
//! Run telemetry:
//! - Runtime model: `Gemini` (generic runtime identifier only)
//! - Local timestamp: `2026-12-23T03:24:05-06:00` (`America/Chicago`)
//! - UTC timestamp: `2026-12-23T09:24:05Z`
//! - Seed: `Gemini|2026-12-23T03:24:05-06:00|2026-12-23T09:24:05Z`

use std::collections::BTreeMap;
use std::str::FromStr;

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramSpec, export};
use id_worlds::program_gallery::{Gallery, MAX_QUERY_BYTES, SearchError, SearchQuery};
use id_worlds::program_gallery_admission::{
    Admission, AdmissionAction, AdmissionConfig, AdmissionError, AdmissionPosture, MAX_NOTE_BYTES,
    ReasonClass,
};
use id_worlds::program_gallery_operator::{
    MAX_OPERATOR_TAGS, MAX_TITLE_BYTES, OperatorError, OperatorOverlay, SignedCollection,
    check_author_key,
};
use id_worlds::program_registry::{AdmitAll, Registry};
use proptest::prelude::*;

fn reason_strategy() -> impl Strategy<Value = ReasonClass> {
    prop_oneof![
        Just(ReasonClass::IllegalContent),
        Just(ReasonClass::Malware),
        Just(ReasonClass::Spam),
        Just(ReasonClass::Policy),
    ]
}

fn posture_strategy() -> impl Strategy<Value = AdmissionPosture> {
    prop_oneof![
        Just(AdmissionPosture::Open),
        Just(AdmissionPosture::Reviewed),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `Gallery` + `Admission` (`Open` vs `Reviewed`) + `TransparencyList` enforce
    /// exact listing visibility, pending/approve/remove/reinstate transitions, and
    /// search index consistency.
    #[test]
    fn gallery_admission_lifecycle_and_search_visibility(
        author_seed in any::<[u8; 32]>(),
        posture in posture_strategy(),
        reason in reason_strategy(),
        prog_name in "[a-z][a-z0-9-]{2,10}",
        version in 1u64..=100,
        at_ts in 1_000u64..=1_000_000_000,
    ) {
        let author_key = SigningKey::from_bytes(&author_seed);
        let Ok(bundle) = export(
            format!("{prog_name}-v{version}").into_bytes(),
            ProgramSpec {
                name: &prog_name,
                version,
                licence: None,
                description: Some("proptest gallery bundle"),
                categories: &["tools"],
                http_fetch_sources: &[],
                level: None,
            },
            &author_key,
        ) else {
            return Err(TestCaseError::fail("export must succeed for valid spec"));
        };
        let bundle_bytes = bundle.to_bytes();

        let config = AdmissionConfig {
            posture,
            ..AdmissionConfig::default()
        };
        prop_assert!(config.validate().is_ok());

        let mut gallery = Gallery::with_admission(
            Registry::in_memory(AdmitAll),
            Admission::with_config(config),
        );
        let pub_res = gallery.publish(&bundle_bytes);
        prop_assert!(pub_res.is_ok());
        let Ok(record) = pub_res else {
            return Ok(());
        };
        let Ok(record_manifest) = record.verify() else {
            return Err(TestCaseError::fail("published record must verify"));
        };
        let hash = record_manifest.content_hash.clone();

        match posture {
            AdmissionPosture::Open => {
                prop_assert!(gallery.lists(&hash));
                prop_assert!(gallery.pending().is_empty());
            }
            AdmissionPosture::Reviewed => {
                prop_assert!(!gallery.lists(&hash));
                prop_assert_eq!(gallery.pending().len(), 1);

                // Approving transitions from pending to listed
                prop_assert!(gallery.approve(&hash).is_ok());
                prop_assert!(gallery.lists(&hash));
                prop_assert!(gallery.pending().is_empty());
            }
        }

        // Removing hides from listing and appends a Removed transparency entry
        let rem = gallery.remove(&hash, reason, at_ts, Some("audit test".to_owned()));
        prop_assert!(rem.is_ok());
        prop_assert!(!gallery.lists(&hash));
        if let Ok(entry) = rem {
            prop_assert_eq!(entry.action, AdmissionAction::Removed);
            prop_assert!(entry.hides());
            prop_assert_eq!(entry.reason, reason);
        }

        // Reinstating restores visibility and references the removal sequence
        let rein = gallery.reinstate(&hash, at_ts.saturating_add(1), None);
        prop_assert!(rein.is_ok());
        prop_assert!(gallery.lists(&hash));
        if let Ok(entry) = rein {
            prop_assert_eq!(entry.action, AdmissionAction::Reinstated);
            prop_assert!(!entry.hides());
            prop_assert!(entry.reverses.is_some());
        }

        // Search query exceeding MAX_QUERY_BYTES fails cleanly with SearchError
        let oversized = SearchQuery {
            text: Some("a".repeat(MAX_QUERY_BYTES + 1)),
            ..SearchQuery::default()
        };
        prop_assert!(matches!(gallery.search(&oversized), Err(SearchError::QueryTooLong(..))));

        // Note over MAX_NOTE_BYTES is refused on remove
        let long_note = "x".repeat(MAX_NOTE_BYTES + 1);
        prop_assert!(matches!(
            gallery.remove(&hash, reason, at_ts.saturating_add(2), Some(long_note)),
            Err(AdmissionError::Note)
        ));
    }

    /// `SignedCollection::sign` -> `verify` -> `Gallery::feature` and
    /// `OperatorOverlay::check` -> `Gallery::set_overlay` preserve signatures,
    /// reject tampering and over-limit inputs, and round-trip cleanly.
    #[test]
    fn operator_signed_collection_and_overlay_invariants(
        op_seed in any::<[u8; 32]>(),
        author_seed in any::<[u8; 32]>(),
        col_name in "[a-z][a-z0-9-]{1,12}",
        title in "[A-Za-z0-9 _-]{1,40}",
        revision in 1u64..=100,
        tags in prop::collection::vec("[a-z][a-z0-9-]{1,8}", 0..4),
    ) {
        let op_key = SigningKey::from_bytes(&op_seed);
        let author_key = SigningKey::from_bytes(&author_seed);
        let Ok(bundle) = export(
            b"operator-test-payload".to_vec(),
            ProgramSpec {
                name: "sample-app",
                version: 1,
                licence: None,
                description: Some("operator overlay test"),
                categories: &["games"],
                http_fetch_sources: &[],
                level: None,
            },
            &author_key,
        ) else {
            return Err(TestCaseError::fail("export must succeed"));
        };

        let mut gallery = Gallery::new(Registry::in_memory(AdmitAll));
        let Ok(record) = gallery.publish(&bundle.to_bytes()) else {
            return Err(TestCaseError::fail("publish must succeed"));
        };
        let Ok(record_manifest) = record.verify() else {
            return Err(TestCaseError::fail("published record must verify"));
        };
        let identity = record_manifest.identity();
        let author_hex = identity.author.clone();
        prop_assert!(check_author_key(&author_hex).is_ok());

        // Sign, verify, and feature collection
        let signed_res = SignedCollection::sign(
            &col_name,
            &title,
            revision,
            vec![identity],
            &op_key,
        );
        prop_assert!(signed_res.is_ok());
        if let Ok(signed) = signed_res {
            let verified = signed.verify();
            prop_assert!(verified.is_ok());
            if let Ok(col) = verified {
                prop_assert_eq!(col.name.as_str(), col_name.as_str());
                prop_assert_eq!(col.title.as_str(), title.as_str());
                prop_assert_eq!(col.revision, revision);
                prop_assert_eq!(col.items.len(), 1);
            }

            prop_assert_eq!(gallery.feature(&signed), Ok(true));
            prop_assert!(gallery.collection(&signed.verify().map(|c| c.operator).unwrap_or_default(), &col_name).is_some());

            // Tampering collection text invalidates signature
            let mut tampered = signed;
            tampered.collection.push(' ');
            prop_assert_eq!(tampered.verify(), Err(OperatorError::Signature));
        }

        // Oversized title rejected
        let big_title = "t".repeat(MAX_TITLE_BYTES + 1);
        prop_assert!(matches!(
            SignedCollection::sign(&col_name, &big_title, revision, Vec::new(), &op_key),
            Err(OperatorError::Collection(_))
        ));

        // Valid OperatorOverlay applies cleanly; > MAX_OPERATOR_TAGS fails check
        let mut programs_map = BTreeMap::new();
        programs_map.insert(record_manifest.content_hash.clone(), tags);
        let overlay = OperatorOverlay {
            programs: programs_map,
            authors: BTreeMap::new(),
        };
        prop_assert!(overlay.check().is_ok());
        prop_assert!(gallery.set_overlay(overlay).is_ok());

        let mut bad_map = BTreeMap::new();
        bad_map.insert(
            record_manifest.content_hash,
            (0..=MAX_OPERATOR_TAGS).map(|i| format!("tag-{i}")).collect(),
        );
        let bad_overlay = OperatorOverlay {
            programs: bad_map,
            authors: BTreeMap::new(),
        };
        prop_assert!(matches!(bad_overlay.check(), Err(OperatorError::Overlay(_))));
    }

    /// `ReasonClass` and `AdmissionPosture` string round-trips (`as_str` / `FromStr`)
    /// are exact bijections.
    #[test]
    fn admission_enums_from_str_roundtrip(
        reason in reason_strategy(),
        posture in posture_strategy(),
    ) {
        prop_assert_eq!(ReasonClass::from_str(reason.as_str()), Ok(reason));
        prop_assert_eq!(AdmissionPosture::from_str(posture.as_str()), Ok(posture));
    }
}
