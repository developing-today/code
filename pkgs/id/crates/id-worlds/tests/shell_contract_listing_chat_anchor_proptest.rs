//! Property-based tests for `shell_contract`, `shell_listing`, and
//! `chat_anchor_render` (Wave 5 #2 audit, Refs #20785).

#![allow(missing_docs)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_store::chat_anchor::LinkState;
use id_worlds::chat_anchor_render::render_anchor_header;
use id_worlds::shell_contract::{
    Conformance, Phase, SHELL_CONTRACT_VERSION, ShellContract, ShellSuite, Side, check_transcript,
};
use id_worlds::shell_listing::{
    CONFORMANCE_REPORT_EVIDENCE, ListingArtifact, ListingContractPin, ListingError,
    ListingEvidence, ListingSource, ListingStatement, SHELL_LISTING_PROFILE,
    SHELL_LISTING_PROFILE_VERSION, ShellListing, blake3_digest, contract_digest, publish_listing,
    read_listing,
};
use proptest::prelude::*;
use serde_json::json;

fn link_state(idx: u8) -> LinkState {
    match idx % 5 {
        0 => LinkState::Current,
        1 => LinkState::Relocated,
        2 => LinkState::Disputed,
        3 => LinkState::Tombstoned,
        _ => LinkState::Unbound,
    }
}

fn valid_listing(name: String, version: String, seed: u8) -> ShellListing {
    let mut sends = BTreeSet::new();
    sends.insert("join".to_owned());
    let mut presents = BTreeSet::new();
    presents.insert("view".to_owned());

    ShellListing {
        profile: SHELL_LISTING_PROFILE.to_owned(),
        profile_version: SHELL_LISTING_PROFILE_VERSION,
        requires: Vec::new(),
        artifact: ListingArtifact {
            name,
            version,
            digest: blake3_digest(&[seed; 16]),
        },
        source: ListingSource {
            location: "https://example.invalid/shell".to_owned(),
            license: "MIT".to_owned(),
        },
        targets: vec!["x86_64-unknown-linux-gnu".to_owned()],
        contract: ListingContractPin {
            version: SHELL_CONTRACT_VERSION,
            revision: 1,
            digest: contract_digest(),
        },
        statement: ListingStatement {
            sends,
            presents,
            providers: Vec::new(),
            workflow: vec!["join".to_owned()],
        },
        exclusions: Vec::new(),
        evidence: vec![ListingEvidence {
            kind: CONFORMANCE_REPORT_EVIDENCE.to_owned(),
            digest: blake3_digest(&[seed.wrapping_add(1); 16]),
        }],
        extensions: BTreeMap::new(),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_chat_anchor_render_invariants_and_control_char_sanitization(
        target_id in "[a-z0-9_-]{1,16}",
        relation in "[a-z_]{1,12}",
        state_idx in 0u8..5u8,
        surface in prop::option::of("[A-Za-z0-9 \t\r\n]{1,20}"),
        part_label in prop::option::of("[A-Za-z0-9 \t\r\n]{1,12}"),
        fragment in prop::option::of("pa1:[a-z0-9]{1,8}"),
    ) {
        let state = link_state(state_idx);
        let rendered = render_anchor_header(
            &target_id,
            &relation,
            state,
            surface.as_deref(),
            part_label.as_deref(),
            fragment.as_deref(),
        );

        if state == LinkState::Unbound {
            prop_assert!(rendered.is_none());
            return Ok(());
        }

        let Some(line) = rendered else {
            prop_assert!(false, "non-unbound anchor must render");
            return Ok(());
        };
        prop_assert!(line.starts_with("anchored: "));
        prop_assert!(!line.chars().any(char::is_control));

        let expected_ref = match fragment.as_deref() {
            Some(frag) => format!("id://{target_id}#{frag}"),
            None => format!("id://{target_id}"),
        };
        prop_assert!(line.contains(&expected_ref));
        prop_assert!(line.contains(&format!("({relation})")), "assertion failed");

        match state {
            LinkState::Disputed => prop_assert!(line.ends_with(" [disputed]")),
            LinkState::Tombstoned => {
                prop_assert!(line.ends_with(" [tombstoned]"));
                prop_assert!(line.contains("[deleted]("));
            }
            LinkState::Current | LinkState::Relocated => {
                prop_assert!(!line.ends_with(" [disputed]"));
                prop_assert!(!line.ends_with(" [tombstoned]"));
            }
            LinkState::Unbound => {}
        }

        if state != LinkState::Tombstoned && surface.is_none() {
            // Unresolved target must emit canonical reference without markdown label.
            prop_assert!(line.starts_with(&format!("anchored: {expected_ref} ({relation})")), "assertion failed");
        }
    }

    #[test]
    fn prop_shell_contract_embedded_valid_and_unknown_frames_violate(
        bogus_type in "[a-z]{1,10}_unknown_frame",
        extra_client_frames in 1usize..5usize,
    ) {
        let Ok(contract) = ShellContract::embedded() else {
            prop_assert!(false, "embedded shell contract must parse");
            return Ok(());
        };
        prop_assert_eq!(contract.version, SHELL_CONTRACT_VERSION);
        prop_assert!(ShellSuite::embedded().is_ok());

        let mut conf = Conformance::new(contract);
        prop_assert_eq!(conf.phase(), Phase::Opening);

        let bad_frame = json!({ "type": bogus_type });
        conf.client(&bad_frame);
        prop_assert_eq!(conf.violations().len(), 1);
        prop_assert_eq!(conf.violations()[0].side, Side::Client);
        prop_assert_eq!(conf.violations()[0].index, 0);

        // Server error during Opening transitions phase to Closed.
        let err_frame = json!({ "type": "error", "code": "bad_request", "message": "nope" });
        conf.server(&err_frame);
        prop_assert_eq!(conf.phase(), Phase::Closed);

        // Any subsequent client frame after Closed records a violation.
        let before = conf.violations().len();
        for _ in 0..extra_client_frames {
            conf.client(&bad_frame);
        }
        let violations = conf.finish();
        prop_assert_eq!(violations.len(), before + extra_client_frames);

        // Transcript checker must mirror single-frame violation detection.
        let transcript = format!(
            "{{\"from\":\"client\",\"frame\":{{\"type\":\"{bogus_type}\"}}}}\n"
        );
        let tx_res = check_transcript(contract, &transcript);
        prop_assert!(tx_res.is_ok());
        if let Ok(tx_violations) = tx_res {
            prop_assert_eq!(tx_violations.len(), 1);
            prop_assert_eq!(tx_violations[0].side, Side::Client);
        }
    }

    #[test]
    fn prop_shell_listing_parse_publish_read_roundtrip_and_malformed_rejection(
        name in "[a-z][a-z0-9-]{1,14}",
        version in "[0-9]{1,2}\\.[0-9]{1,2}\\.[0-9]{1,2}",
        bundle_version in 1u64..1_000u64,
        seed in any::<u8>(),
    ) {
        let listing = valid_listing(name, version, seed);
        let Ok(bytes) = listing.to_bytes() else {
            prop_assert!(false, "valid listing must serialize");
            return Ok(());
        };
        let parsed = ShellListing::parse(&bytes);
        prop_assert!(parsed.is_ok());
        if let Ok(roundtrip) = parsed {
            prop_assert_eq!(roundtrip, listing.clone());
        }

        let publisher = SigningKey::from_bytes(&[seed.wrapping_add(13); 32]);
        let bundle_res = publish_listing(&listing, bundle_version, &publisher);
        prop_assert!(bundle_res.is_ok());
        if let Ok(bundle) = bundle_res {
            let signed_res = read_listing(&bundle.to_bytes());
            prop_assert!(signed_res.is_ok());
            if let Ok(signed) = signed_res {
                prop_assert_eq!(signed.version, bundle_version);
                prop_assert_eq!(signed.listing, listing.clone());
            }
        }

        // Empty targets or malformed digest must be refused.
        let mut bad_targets = listing.clone();
        bad_targets.targets.clear();
        let Ok(bad_bytes) = bad_targets.to_bytes() else {
            prop_assert!(false, "to_bytes should still encode struct");
            return Ok(());
        };
        prop_assert!(matches!(
            ShellListing::parse(&bad_bytes),
            Err(ListingError::Malformed(_))
        ));

        let mut bad_digest = listing;
        bad_digest.artifact.digest = "sha256:not-blake3".to_owned();
        let Ok(bad_d_bytes) = bad_digest.to_bytes() else {
            prop_assert!(false, "to_bytes should still encode struct");
            return Ok(());
        };
        prop_assert!(matches!(
            ShellListing::parse(&bad_d_bytes),
            Err(ListingError::Malformed(_))
        ));
    }
}
