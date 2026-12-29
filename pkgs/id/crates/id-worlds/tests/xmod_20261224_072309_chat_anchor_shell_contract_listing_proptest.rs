//! Cross-module property-based integration tests for `chat_anchor_render`,
//! `shell_contract`, and `shell_listing` (Refs #20785).

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_store::chat_anchor::LinkState;
use id_worlds::chat_anchor_render::render_anchor_header;
use id_worlds::shell_contract::{
    Phase, SHELL_CONTRACT_JSON, SHELL_CONTRACT_VERSION, ShellContract,
};
use id_worlds::shell_listing::{
    CONFORMANCE_REPORT_EVIDENCE, ListingArtifact, ListingContractPin, ListingEvidence,
    ListingSource, ListingStatement, SHELL_LISTING_PROFILE, SHELL_LISTING_PROFILE_VERSION,
    ShellListing, publish_listing, read_listing,
};
use proptest::prelude::*;
use serde_json::json;

fn arb_link_state() -> impl Strategy<Value = LinkState> {
    prop_oneof![
        Just(LinkState::Current),
        Just(LinkState::Relocated),
        Just(LinkState::Disputed),
        Just(LinkState::Tombstoned),
        Just(LinkState::Unbound),
    ]
}

fn arb_phase() -> impl Strategy<Value = Phase> {
    prop_oneof![
        Just(Phase::Opening),
        Just(Phase::Query),
        Just(Phase::Install),
        Just(Phase::Joined),
        Just(Phase::Closed),
    ]
}

proptest! {
    #[test]
    fn render_anchor_header_unbound_is_none_and_resolved_sanitizes_control_chars(
        target_id in "[a-z0-9]{4,16}",
        relation in "[a-z]{3,12}",
        state in arb_link_state(),
        surface in "[a-zA-Z0-9\n\r\t ]{1,24}",
        part in prop::option::of("[a-zA-Z0-9\n\t]{1,12}"),
        fragment in prop::option::of("[a-z0-9_]{1,12}"),
    ) {
        let rendered = render_anchor_header(
            &target_id,
            &relation,
            state,
            Some(&surface),
            part.as_deref(),
            fragment.as_deref(),
        );

        if state == LinkState::Unbound {
            prop_assert!(rendered.is_none());
        } else {
            let line = match rendered {
                Some(line) => line,
                None => return Err(TestCaseError::fail("non-Unbound state must render Some")),
            };
            prop_assert!(!line.chars().any(char::is_control));
            let expected_ref = match &fragment {
                Some(frag) => format!("id://{target_id}#{frag}"),
                None => format!("id://{target_id}"),
            };
            prop_assert!(line.contains(&expected_ref));
            prop_assert!(line.contains(&format!("({relation})")), "expected match");

            match state {
                LinkState::Tombstoned => {
                    prop_assert!(line.contains("[deleted]("));
                    prop_assert!(line.ends_with(" [tombstoned]"));
                }
                LinkState::Disputed => {
                    prop_assert!(line.ends_with(" [disputed]"));
                }
                LinkState::Current | LinkState::Relocated => {
                    prop_assert!(!line.ends_with(" [disputed]"));
                    prop_assert!(!line.ends_with(" [tombstoned]"));
                }
                LinkState::Unbound => {}
            }
        }
    }

    #[test]
    fn render_anchor_header_unresolved_never_discloses_surface_or_part_label(
        target_id in "[a-z0-9]{4,16}",
        relation in "[a-z]{3,12}",
        part in prop::option::of("[a-zA-Z0-9]{1,12}"),
        is_disputed in any::<bool>(),
    ) {
        let state = if is_disputed {
            LinkState::Disputed
        } else {
            LinkState::Current
        };
        let rendered = render_anchor_header(
            &target_id,
            &relation,
            state,
            None,
            part.as_deref(),
            None,
        );
        let line = match rendered {
            Some(line) => line,
            None => return Err(TestCaseError::fail("unresolved non-Unbound anchor must render")),
        };
        let expected_suffix = if is_disputed { " [disputed]" } else { "" };
        let expected = format!("anchored: id://{target_id} ({relation}){expected_suffix}");
        prop_assert_eq!(line, expected);
    }

    #[test]
    fn shell_contract_embedded_parses_and_rejects_unknown_frame_types_every_phase(
        unknown_kind in "x_unknown_[a-z0-9_]{1,16}",
        phase in arb_phase(),
    ) {
        let contract = match ShellContract::embedded() {
            Ok(c) => c,
            Err(err) => return Err(TestCaseError::fail(format!("embedded contract failed: {err}"))),
        };
        prop_assert_eq!(contract.version, SHELL_CONTRACT_VERSION);
        prop_assert!(!contract.client_frames.contains_key(&unknown_kind));

        let frame = json!({ "type": unknown_kind });
        prop_assert!(contract.check_client_frame(&frame, phase).is_err());
    }

    #[test]
    fn shell_contract_rejects_client_frames_outside_allowed_phases_and_non_objects(
        num_val in any::<i64>(),
        bool_val in any::<bool>(),
        phase in arb_phase(),
    ) {
        let contract = match ShellContract::embedded() {
            Ok(c) => c,
            Err(err) => return Err(TestCaseError::fail(format!("embedded contract failed: {err}"))),
        };

        for non_obj in [json!(num_val), json!(bool_val), json!([]), json!("ping")] {
            prop_assert!(contract.check_client_frame(&non_obj, phase).is_err());
        }

        for (kind, spec) in &contract.client_frames {
            if !spec.phases.contains(&Phase::Closed) {
                let frame = json!({ "type": kind });
                prop_assert!(contract.check_client_frame(&frame, Phase::Closed).is_err());
            }
        }
    }

    #[test]
    fn shell_listing_publish_and_read_round_trip_and_tamper_detection(
        seed in any::<[u8; 32]>(),
        shell_name in "[a-z][a-z0-9-]{2,12}",
        version_num in 1_u64..1000,
        artifact_bytes in prop::collection::vec(any::<u8>(), 1..64),
        report_bytes in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let contract = match ShellContract::embedded() {
            Ok(c) => c,
            Err(err) => return Err(TestCaseError::fail(format!("embedded contract failed: {err}"))),
        };

        let contract_digest = format!("blake3:{}", blake3::hash(SHELL_CONTRACT_JSON.as_bytes()).to_hex());
        let artifact_digest = format!("blake3:{}", blake3::hash(&artifact_bytes).to_hex());
        let report_digest = format!("blake3:{}", blake3::hash(&report_bytes).to_hex());

        let mut sends = BTreeSet::new();
        sends.insert("join".to_owned());
        let mut presents = BTreeSet::new();
        presents.insert("welcome".to_owned());

        let listing = ShellListing {
            profile: SHELL_LISTING_PROFILE.to_owned(),
            profile_version: SHELL_LISTING_PROFILE_VERSION,
            requires: Vec::new(),
            artifact: ListingArtifact {
                name: shell_name,
                version: format!("0.1.{version_num}"),
                digest: artifact_digest,
            },
            source: ListingSource {
                location: "https://example.invalid/shell".to_owned(),
                license: "MIT".to_owned(),
            },
            targets: vec!["x86_64-unknown-linux-gnu".to_owned()],
            contract: ListingContractPin {
                version: contract.version,
                revision: contract.revision,
                digest: contract_digest,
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
                digest: report_digest,
            }],
            extensions: BTreeMap::new(),
        };

        let key = SigningKey::from_bytes(&seed);
        let bundle = match publish_listing(&listing, version_num, &key) {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("publish_listing failed: {err}"))),
        };

        let encoded = bundle.to_bytes();
        let decoded = match read_listing(&encoded) {
            Ok(d) => d,
            Err(err) => return Err(TestCaseError::fail(format!("read_listing failed: {err}"))),
        };
        prop_assert_eq!(decoded.version, version_num);
        prop_assert_eq!(decoded.listing, listing);

        if let Some(last) = encoded.len().checked_sub(1) {
            let mut tampered = encoded;
            tampered[last] ^= 0xFF;
            prop_assert!(read_listing(&tampered).is_err());
        }
    }
}
