//! Cross-module property-based integration tests spanning `shell_listing`,
//! `shell_contract`, and `world_terminal` (audit run `20261223-043808`).
//!
//! Exercises signed shell listing round-trips and fail-closed inspection
//! against the embedded `ShellContract`, transcript conformance and redacted-key
//! projection checks, and `TerminalProfile` / `DisplayMode` / `TextDelta` /
//! Kitty + Sixel graphics encoder invariants.

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_worlds::shell_contract::{Conformance, Phase, ShellContract, Side, check_transcript};
use id_worlds::shell_listing::{
    CONFORMANCE_REPORT_EVIDENCE, Compatibility, EvidenceBasis, EvidenceStanding, Freshness,
    InspectContext, ListingArtifact, ListingContractPin, ListingEvidence, ListingSource,
    ListingStatement, PublisherStanding, RegistryObservation, SHELL_LISTING_PROFILE,
    SHELL_LISTING_PROFILE_VERSION, ShellListing, blake3_digest, contract_digest, inspect,
    publish_listing, read_listing,
};
use id_worlds::world_terminal::{
    DisplayMode, PresentationTier, ProbeOutcome, TerminalProfile, TextDelta, TierPresenter,
    encode_kitty_graphics, encode_sixel,
};
use proptest::prelude::*;
use serde_json::json;

fn arb_slug() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{2,14}"
}

fn arb_display_mode() -> impl Strategy<Value = DisplayMode> {
    prop_oneof![
        Just(DisplayMode::Auto),
        Just(DisplayMode::Alternate),
        Just(DisplayMode::Primary),
        Just(DisplayMode::Text),
    ]
}

fn arb_terminal_profile() -> impl Strategy<Value = TerminalProfile> {
    (
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
    )
        .prop_map(
            |(cpr, indexed_color, kitty_graphics, sixel_graphics, sync_out, kitty_kb)| {
                TerminalProfile {
                    cursor_position_report: cpr,
                    indexed_color,
                    kitty_graphics,
                    sixel_graphics,
                    synchronized_output: sync_out,
                    kitty_keyboard: kitty_kb,
                    ..TerminalProfile::default()
                }
            },
        )
}

fn build_matching_report(
    contract: &ShellContract,
    listing: &ShellListing,
    passed: bool,
) -> Result<Vec<u8>, TestCaseError> {
    let raw_hex = listing
        .contract
        .digest
        .strip_prefix("blake3:")
        .ok_or_else(|| TestCaseError::fail("contract digest missing blake3 prefix"))?;
    let target = listing
        .targets
        .first()
        .cloned()
        .ok_or_else(|| TestCaseError::fail("listing targets empty"))?;
    let report = json!({
        "schema": "id-shell-conformance-report",
        "schema_version": 1,
        "profile": "strict-public/v1",
        "passed": passed,
        "contract": {
            "version": contract.version,
            "revision": contract.revision,
            "digest": {
                "algorithm": "blake3",
                "value": raw_hex,
            }
        },
        "checks": [
            {
                "artifact": {
                    "name": listing.artifact.name,
                    "version": listing.artifact.version,
                    "digest": listing.artifact.digest,
                },
                "target": target,
                "statement": {
                    "sends": listing.statement.sends.iter().cloned().collect::<Vec<_>>(),
                    "presents": listing.statement.presents.iter().cloned().collect::<Vec<_>>(),
                    "providers": listing.statement.providers,
                    "workflow": listing.statement.workflow,
                },
                "checks": [
                    { "outcome": if passed { "pass" } else { "fail" } }
                ]
            }
        ]
    });
    serde_json::to_vec(&report).map_err(|err| TestCaseError::fail(format!("encode report: {err}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_listing_roundtrip_and_contract_pin_inspection(
        artifact_name in arb_slug(),
        artifact_bytes in proptest::collection::vec(any::<u8>(), 1..64),
        key_seed in any::<[u8; 32]>(),
        version in 1_u64..1000_u64,
        observed_at in 1_000_u64..50_000_u64,
        age in 0_u64..2_000_u64,
        max_age_secs in 0_u64..2_000_u64,
        trust_publisher in any::<bool>(),
        listed in any::<bool>(),
        report_passed in any::<bool>(),
    ) {
        let contract = ShellContract::embedded()
            .map_err(|err| TestCaseError::fail(format!("embedded contract failed: {err}")))?;
        let signing_key = SigningKey::from_bytes(&key_seed);
        let artifact_digest = blake3_digest(&artifact_bytes);

        let mut sends = BTreeSet::new();
        sends.insert("join".to_owned());
        let mut presents = BTreeSet::new();
        presents.insert("view".to_owned());

        let mut listing = ShellListing {
            profile: SHELL_LISTING_PROFILE.to_owned(),
            profile_version: SHELL_LISTING_PROFILE_VERSION,
            requires: Vec::new(),
            artifact: ListingArtifact {
                name: artifact_name,
                version: "1.0.0".to_owned(),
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
                digest: contract_digest(),
            },
            statement: ListingStatement {
                sends,
                presents,
                providers: Vec::new(),
                workflow: vec!["join".to_owned()],
            },
            exclusions: Vec::new(),
            evidence: Vec::new(),
            extensions: BTreeMap::new(),
        };

        let report_bytes = build_matching_report(contract, &listing, report_passed)?;
        let report_digest = blake3_digest(&report_bytes);
        listing.evidence.push(ListingEvidence {
            kind: CONFORMANCE_REPORT_EVIDENCE.to_owned(),
            digest: report_digest,
        });

        let bundle = publish_listing(&listing, version, &signing_key)
            .map_err(|err| TestCaseError::fail(format!("publish_listing failed: {err}")))?;
        let raw_bundle = bundle.to_bytes();
        let signed = read_listing(&raw_bundle)
            .map_err(|err| TestCaseError::fail(format!("read_listing failed: {err}")))?;
        prop_assert_eq!(&signed.listing, &listing);
        prop_assert_eq!(signed.version, version);

        let mut trusted_publishers = BTreeSet::new();
        if trust_publisher {
            trusted_publishers.insert(signed.publisher.clone());
        }
        let trusted_verifiers = BTreeSet::new();
        let reports = vec![report_bytes];
        let now = observed_at.saturating_add(age);
        let ctx = InspectContext {
            contract,
            trusted_publishers: &trusted_publishers,
            reports: &reports,
            trusted_verifiers: &trusted_verifiers,
            verifications: &[],
            observation: Some(RegistryObservation {
                registry: "test-registry".to_owned(),
                observed_at,
                listed,
            }),
            now,
            max_age_secs,
        };

        let inspection = inspect(&signed, &ctx);
        let expected_standing = if trust_publisher {
            PublisherStanding::Trusted
        } else {
            PublisherStanding::Unknown
        };
        prop_assert_eq!(inspection.standing, expected_standing);
        prop_assert_eq!(&inspection.compatibility, &Compatibility::Matches);

        let is_fresh = now.saturating_sub(observed_at) <= max_age_secs;
        let expected_freshness = if is_fresh {
            Freshness::Fresh { observed_at }
        } else {
            Freshness::Stale { observed_at }
        };
        prop_assert_eq!(inspection.freshness, expected_freshness);

        if report_passed {
            prop_assert_eq!(
                &inspection.evidence,
                &EvidenceStanding::Passed(EvidenceBasis::SelfReported)
            );
        } else {
            prop_assert!(matches!(inspection.evidence, EvidenceStanding::Mismatch(_)));
        }

        let expected_compat = trust_publisher && report_passed && is_fresh && listed;
        prop_assert_eq!(inspection.shows_current_compatibility(), expected_compat);

        // Unknown required profile must fail closed on compatibility.
        let mut required_listing = listing;
        required_listing.requires.push("future-ext-v99".to_owned());
        let req_bundle = publish_listing(&required_listing, version + 1, &signing_key)
            .map_err(|err| TestCaseError::fail(format!("publish required listing: {err}")))?;
        let req_signed = read_listing(&req_bundle.to_bytes())
            .map_err(|err| TestCaseError::fail(format!("read required listing: {err}")))?;
        let req_inspection = inspect(&req_signed, &ctx);
        prop_assert!(matches!(
            req_inspection.compatibility,
            Compatibility::Incompatible(_)
        ));
        prop_assert!(!req_inspection.shows_current_compatibility());
    }

    #[test]
    fn prop_contract_conformance_closed_phase_and_redaction(
        leaked_seed in 1_u64..u64::MAX,
    ) {
        let contract = ShellContract::embedded()
            .map_err(|err| TestCaseError::fail(format!("embedded contract failed: {err}")))?;

        // An error server frame during Opening transitions Conformance to Closed;
        // any subsequent client frame must produce a Side::Client violation.
        let mut conf = Conformance::new(contract);
        prop_assert_eq!(conf.phase(), Phase::Opening);

        let error_frame = json!({
            "type": "error",
            "code": "bad_request",
            "message": "opening rejected"
        });
        conf.server(&error_frame);
        prop_assert_eq!(conf.phase(), Phase::Closed);

        let late_client = json!({ "type": "quit" });
        conf.client(&late_client);
        let violations = conf.finish();
        prop_assert!(violations.iter().any(|v| v.side == Side::Client));

        // Server frames carrying a non-zero redacted key (if any are configured)
        // must fail check_server_frame and be reported identically by check_transcript.
        if let Some(redacted_key) = contract.redacted_keys.first() {
            let leaking_frame = json!({
                "type": "error",
                "code": "leak_probe",
                "message": "probe",
                redacted_key: leaked_seed,
            });
            let direct_err = contract.check_server_frame(&leaking_frame);
            prop_assert!(direct_err.is_err());

            let transcript = format!(
                "{{\"from\":\"server\",\"frame\":{}}}\n",
                leaking_frame
            );
            let transcript_violations = check_transcript(contract, &transcript)
                .map_err(|err| TestCaseError::fail(format!("check_transcript failed: {err}")))?;
            prop_assert_eq!(transcript_violations.len(), 1);
            prop_assert_eq!(transcript_violations[0].side, Side::Server);
        }
    }

    #[test]
    fn prop_terminal_mode_tier_and_text_delta_parity(
        profile in arb_terminal_profile(),
        mode in arb_display_mode(),
        prev in proptest::collection::vec("[a-zA-Z0-9 _.-]{0,24}", 0..16),
        next in proptest::collection::vec("[a-zA-Z0-9 _.-]{0,24}", 0..16),
    ) {
        prop_assert_eq!(DisplayMode::parse(mode.name()), Some(mode));

        let mut outcome = ProbeOutcome::default();
        outcome.profile = profile;
        let selected_tier = mode.tier(&outcome);
        match mode {
            DisplayMode::Text => prop_assert_eq!(selected_tier, PresentationTier::Tier3),
            DisplayMode::Alternate | DisplayMode::Primary => {
                if (profile.kitty_graphics || profile.sixel_graphics) && profile.synchronized_output {
                    prop_assert_eq!(selected_tier, PresentationTier::Tier1);
                } else {
                    prop_assert_eq!(selected_tier, PresentationTier::Tier2);
                }
            }
            DisplayMode::Auto => prop_assert_eq!(selected_tier, profile.tier()),
        }

        // TextDelta parity oracle: applying delta between prev and next yields exact next.
        let delta = TextDelta::between(&prev, &next);
        prop_assert_eq!(delta.apply(&prev), next.clone());

        let mut presenter = TierPresenter::for_mode(profile, mode);
        prop_assert_eq!(presenter.tier(), selected_tier);
        let d1 = presenter.render_text_delta(&prev);
        prop_assert_eq!(d1.apply(&[]), prev);
        let bytes_after_first = presenter.counters().presenter_bytes;
        let d2 = presenter.render_text_delta(&next);
        prop_assert_eq!(d2.apply(&d1.apply(&[])), next);
        if d2.is_empty() {
            prop_assert_eq!(presenter.counters().presenter_bytes, bytes_after_first);
        } else {
            prop_assert!(presenter.counters().presenter_bytes >= bytes_after_first);
        }

        // Non-Tier1 presenters must refuse image presentation.
        if selected_tier != PresentationTier::Tier1 {
            prop_assert!(presenter.present_image(&[1, 2, 3], 1, 1).is_none());
        }
    }

    #[test]
    fn prop_kitty_and_sixel_encoder_dimension_bounds(
        width in 1_usize..=6_usize,
        height in 1_usize..=6_usize,
        r in any::<u8>(),
        g in any::<u8>(),
        b in any::<u8>(),
    ) {
        let pixels = width * height;
        let mut rgb = Vec::with_capacity(pixels * 3);
        for _ in 0..pixels {
            rgb.push(r);
            rgb.push(g);
            rgb.push(b);
        }

        let kitty = encode_kitty_graphics(&rgb, width, height);
        prop_assert!(kitty.as_deref().is_some_and(|s| s.starts_with("\x1b_G")));

        let sixel = encode_sixel(&rgb, width, height);
        prop_assert!(sixel.as_deref().is_some_and(|s| s.starts_with("\x1bPq")));

        // Zero dimension and truncated buffers must fail closed with None.
        prop_assert!(encode_kitty_graphics(&rgb, 0, height).is_none());
        prop_assert!(encode_sixel(&rgb, width, 0).is_none());
        prop_assert!(encode_kitty_graphics(&rgb[..rgb.len() - 1], width, height).is_none());
        prop_assert!(encode_sixel(&rgb[..rgb.len() - 1], width, height).is_none());
    }
}
