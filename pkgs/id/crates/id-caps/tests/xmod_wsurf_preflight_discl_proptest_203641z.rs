//! Property-based tests for `work_surfaces`, `preflight_text`, and `cap_disclosure`.
//!
//! Producer batch telemetry:
//! - Model: Gemini (runtime exposes only the generic name `Gemini`)
//! - Run (UTC): 2026-12-24T20:36:41Z
//! - Run (America/Chicago): 2026-12-24T14:36:41-06:00
//! - Seed: Gemini|2026-12-24T20:36:41Z|2026-12-24T14:36:41-06:00
//! - Slice: work_surfaces × preflight_text × cap_disclosure

use std::collections::{BTreeMap, BTreeSet};

use id_caps::cap_agreement::PreflightRefusal;
use id_caps::cap_disclosure::{
    BoundCapabilityScan, CapabilityDisclosure, DisclosureError, ReleaseAuditTarget,
    ReleaseCapabilityDisclosure, ReleaseDisclosureError,
};
use id_caps::preflight::{Disagreement, DisagreementKind, PreflightReport, Side};
use id_caps::preflight_text::{render_compatibility, render_refusal};
use id_caps::role_config::RoleRegistry;
use id_caps::used_caps::UsedCaps;
use id_caps::work_surfaces::{
    BoardDefinition, ConflictModel, DocumentDefinition, EditOp, ItemDraft, Priority, ReviewState,
    SurfaceActor, SurfaceError, SurfaceId, WorkSurfaces,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn arb_disagreement_kind() -> impl Strategy<Value = DisagreementKind> {
    prop_oneof![
        Just(DisagreementKind::ScannedExceedsDeclared),
        Just(DisagreementKind::NotOffered),
        Just(DisagreementKind::DeclaredNotScanned),
        Just(DisagreementKind::ComponentNotOffered),
        Just(DisagreementKind::ScanUncertified),
    ]
}

fn arb_side() -> impl Strategy<Value = Option<Side>> {
    prop_oneof![
        Just(None),
        Just(Some(Side::Declared)),
        Just(Some(Side::Scanned)),
        Just(Some(Side::Offered)),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn work_surfaces_board_owner_lifecycle_and_claim_expiry(
        board_name in "[a-z][a-z0-9_-]{1,12}",
        title in "[a-zA-Z0-9 ]{1,24}".prop_filter(
            "title stays non-blank",
            |t| t.chars().any(|c| c.is_ascii_alphanumeric()),
        ),
        t0 in 1_000u64..=50_000u64,
        lease_secs in 10u64..=600u64,
    ) {
        let mut surfaces = WorkSurfaces::new("world-ws");
        let registry = RoleRegistry::new("world");
        let owner = SurfaceActor::owner("owner-1");

        let mut board_def = BoardDefinition::starter(&board_name);
        board_def.claim_lease_secs = lease_secs;
        let Ok(ver) = surfaces.define_board(&owner, board_def, t0) else {
            return Err(TestCaseError::fail("owner define_board must succeed"));
        };
        prop_assert_eq!(ver, 1);

        let draft = ItemDraft {
            title,
            description: "desc".to_owned(),
            priority: Priority::Normal,
            blocked_by: BTreeSet::new(),
            artifacts: Vec::new(),
        };
        let Ok(item_id) = surfaces.create_item(&registry, &owner, &board_name, draft, t0) else {
            return Err(TestCaseError::fail("owner create_item must succeed"));
        };
        prop_assert_eq!(item_id, 1);

        // Claim at version 1 succeeds; stale claim at version 1 after bump fails.
        let Ok(claim) = surfaces.claim(&registry, &owner, &board_name, item_id, 1, t0) else {
            return Err(TestCaseError::fail("initial claim must succeed"));
        };
        prop_assert_eq!(claim.expires_at, t0.saturating_add(lease_secs));

        let stale = surfaces.claim(&registry, &owner, &board_name, item_id, 1, t0 + 1);
        prop_assert!(stale.is_err());

        // Before lease expiry, expire_claims returns nothing; at expiry it reaps the claim.
        let none_expired = surfaces.expire_claims(t0.saturating_add(lease_secs) - 1);
        prop_assert!(none_expired.is_empty());
        let expired = surfaces.expire_claims(t0.saturating_add(lease_secs));
        prop_assert_eq!(expired, vec![(board_name.clone(), item_id)]);

        // Catch-up from revision 0 succeeds for owner.
        let surface_id = SurfaceId::Board(board_name);
        let catch_up = surfaces.catch_up(&registry, &owner, &surface_id, 0, t0 + lease_secs);
        prop_assert!(catch_up.is_ok());
    }

    #[test]
    fn work_surfaces_append_only_document_refuses_replace_and_tracks_history(
        doc_name in "[a-z][a-z0-9_-]{1,12}",
        chunk1 in "[a-zA-Z0-9]{1,20}",
        chunk2 in "[a-zA-Z0-9]{1,20}",
        t0 in 1_000u64..=50_000u64,
    ) {
        let mut surfaces = WorkSurfaces::new("world-doc");
        let registry = RoleRegistry::new("world");
        let owner = SurfaceActor::owner("owner-1");

        let def = DocumentDefinition {
            name: doc_name.clone(),
            conflict_model: ConflictModel::AppendOnly,
            roles: BTreeMap::new(),
        };
        let Ok(ver) = surfaces.define_document(&owner, def, t0) else {
            return Err(TestCaseError::fail("define_document must succeed"));
        };
        prop_assert_eq!(ver, 1);

        // Replace is refused on an AppendOnly document.
        let bad = surfaces.edit_document(
            &registry,
            &owner,
            &doc_name,
            EditOp::Replace { text: chunk1.clone() },
            0,
            t0,
        );
        prop_assert!(matches!(bad, Err(SurfaceError::WrongModel)), "expected Err(SurfaceError::WrongModel)");

        // Two sequential appends advance revision 0 -> 1 -> 2.
        let Ok(rev1) = surfaces.edit_document(
            &registry,
            &owner,
            &doc_name,
            EditOp::Append { text: chunk1.clone() },
            0,
            t0 + 1,
        ) else {
            return Err(TestCaseError::fail("first append must succeed"));
        };
        prop_assert_eq!(rev1, 1);

        let Ok(rev2) = surfaces.edit_document(
            &registry,
            &owner,
            &doc_name,
            EditOp::Append { text: chunk2.clone() },
            rev1,
            t0 + 2,
        ) else {
            return Err(TestCaseError::fail("second append must succeed"));
        };
        prop_assert_eq!(rev2, 2);

        // Review at rev2 succeeds; stale review at rev1 is refused.
        prop_assert!(surfaces
            .review_document(&registry, &owner, &doc_name, ReviewState::InReview, rev1, t0 + 3)
            .is_err());
        prop_assert!(surfaces
            .review_document(&registry, &owner, &doc_name, ReviewState::Approved, rev2, t0 + 4)
            .is_ok());
    }

    #[test]
    fn preflight_text_renders_bounded_and_escaped_output(
        subjects in prop::collection::vec("[a-zA-Z0-9._\n\r\t\"\\\\]{1,120}", 0..=16),
        kinds in prop::collection::vec(arb_disagreement_kind(), 0..=16),
        sides in prop::collection::vec(arb_side(), 0..=16),
        world_id in "[a-z0-9._\n-]{1,40}",
        platform in "[a-z0-9._\n-]{1,40}",
        scanned_uncertified in any::<bool>(),
    ) {
        let len = subjects.len().min(kinds.len()).min(sides.len());
        let mut disagreements = Vec::with_capacity(len);
        for i in 0..len {
            disagreements.push(Disagreement {
                subject: subjects[i].clone(),
                is_component: kinds[i] == DisagreementKind::ComponentNotOffered,
                kind: kinds[i],
                present_on: sides[i],
            });
        }
        let report = PreflightReport {
            disagreements,
            disclosures: Vec::new(),
        };
        let rendered = render_compatibility(&report);
        // Header + at most 128 items + optional omission line = <= 130 lines.
        let line_count = rendered.lines().count();
        prop_assert!(line_count <= 130);
        if report.passes() {
            prop_assert!(rendered.starts_with("Capability compatibility passed.\n"));
        } else {
            prop_assert!(rendered.starts_with("Capability compatibility blocked.\n"));
        }

        let refusal = PreflightRefusal {
            world_id,
            release_digest: "deadbeef".to_owned(),
            client_platform: platform,
            shortfall: None,
            remediations: Vec::new(),
            unsupported_specializations: Vec::new(),
            scanned_uncertified,
            scanned_exceeds_declared: BTreeSet::new(),
            scanned_not_granted: BTreeSet::new(),
        };
        let refusal_text = render_refusal(&refusal);
        prop_assert!(refusal_text.lines().count() <= 130);
        prop_assert!(refusal_text.ends_with('\n'));
    }

    #[test]
    fn cap_disclosure_unknown_uncertified_and_target_binding(
        idx in 0usize..1024usize,
        unknown_cap in "bogus_cap_[a-z]{3,8}_[0-9]{1,3}",
        partial in any::<bool>(),
        release in prop::array::uniform32(any::<u8>()),
        program in prop::array::uniform32(any::<u8>()),
        analyzer in prop::array::uniform32(any::<u8>()),
    ) {
        let manifests = PROVIDER_REGISTRY.entries();
        if manifests.is_empty() {
            return Ok(());
        }
        let known_cap = manifests[idx % manifests.len()].name.to_owned();

        // Unknown requested capability is always rejected.
        let bad_req = BTreeSet::from([unknown_cap]);
        let err = CapabilityDisclosure::from_scan(bad_req, None);
        prop_assert!(matches!(err, Err(DisclosureError::UnknownRequested(_))), "expected Err(DisclosureError::UnknownRequested)");

        // Missing scan yields state "unknown", never certified-empty.
        let req = BTreeSet::from([known_cap.clone()]);
        let Ok(missing) = CapabilityDisclosure::from_scan(req.clone(), None) else {
            return Err(TestCaseError::fail("known requested with None scan must succeed"));
        };
        prop_assert!(missing.is_unknown());
        prop_assert!(!missing.is_certified());
        prop_assert_eq!(missing.state_name(), "unknown");
        prop_assert!(missing.certified_used().is_none());
        prop_assert!(missing.requested_not_observed().is_none());

        // Uncertified scan yields state "not_certified" and hides certified_used.
        let Ok(uncert_scan) = UsedCaps::new(
            BTreeSet::from([known_cap]),
            false,
            BTreeSet::from(["Main.main".to_owned()]),
            partial,
            BTreeSet::new(),
        ) else {
            return Err(TestCaseError::fail("uncertified UsedCaps must construct"));
        };
        let Ok(not_cert) = CapabilityDisclosure::from_scan(req.clone(), Some(&uncert_scan)) else {
            return Err(TestCaseError::fail("uncertified scan disclosure must succeed"));
        };
        prop_assert!(!not_cert.is_certified());
        prop_assert!(!not_cert.is_unknown());
        prop_assert_eq!(not_cert.state_name(), "not_certified");
        prop_assert!(not_cert.certified_used().is_none());
        prop_assert!(not_cert.requested_not_observed().is_none());

        // Release binding accepts matching target and rejects mismatched target.
        let target = ReleaseAuditTarget { release, program };
        let bound = BoundCapabilityScan {
            target,
            analyzer,
            used: &uncert_scan,
        };
        let Ok(envelope) = ReleaseCapabilityDisclosure::from_bound_scan(target, req.clone(), Some(bound)) else {
            return Err(TestCaseError::fail("matching target binding must succeed"));
        };
        prop_assert_eq!(envelope.format_name(), "id.release-capability-audit.v1");
        prop_assert_eq!(envelope.release_blake3().len(), 64);
        prop_assert_eq!(envelope.program_blake3().len(), 64);
        prop_assert!(envelope.analyzer_blake3().is_some());

        let mut other_release = release;
        other_release[0] ^= 0xFF;
        let mismatched_target = ReleaseAuditTarget {
            release: other_release,
            program,
        };
        let mismatch = ReleaseCapabilityDisclosure::from_bound_scan(mismatched_target, req, Some(bound));
        prop_assert_eq!(mismatch, Err(ReleaseDisclosureError::TargetMismatch));
    }
}
