//! Cross-module property-based tests for `cap_agreement` and `embed_coupling`.
//!
//! Producer telemetry:
//! - Active model: Gemini (the executing runtime exposes only the generic name `Gemini`)
//! - Run timestamp (UTC): 2026-12-27T14:33:57Z
//! - Run timestamp (America/Chicago): 2026-12-27T08:33:57-06:00
//! - Randomization seed: Gemini|2026-12-27T14:33:57Z|2026-12-27T08:33:57-06:00

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use id_caps::cap_agreement::{
    InspectionError, SessionCapInspection, SessionCapabilityAgreement,
};
use id_caps::cap_expr::{
    CapExpr, CapOfferSet, CapRequirementsDoc, EvalContext, OptionalClause, ParamVal,
    evaluate_requirements,
};
use id_caps::composition_purity::CapabilityProfile;
use id_caps::embed_coupling::{
    CouplingDirection, EmbedChannel, EmbedDisclosure, EmbedKind, evaluate_embed, unannotated_names,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn build_doc_and_offers(include_tick: bool) -> (CapRequirementsDoc, CapOfferSet) {
    let doc = CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::AllOf(vec![
            CapExpr::atom("Screen"),
            CapExpr::atom_with_params(
                "http.fetch",
                BTreeMap::from([(
                    "allow".to_owned(),
                    ParamVal::StrList(vec!["api.example.com".to_owned()]),
                )]),
            ),
        ]),
        optional: vec![OptionalClause {
            id: "live-tick".to_owned(),
            expr: CapExpr::atom("time.tick"),
            degrade_note: Some("Manual refresh only.".to_owned()),
        }],
    };
    let mut names = vec!["Screen", "http.fetch"];
    if include_tick {
        names.push("time.tick");
    }
    let offers = CapOfferSet::from_names(names).with_param(
        "http.fetch",
        "allow",
        ParamVal::StrList(vec!["api.example.com".to_owned()]),
    );
    (doc, offers)
}

proptest! {
    #[test]
    fn cap_agreement_integrity_peer_match_and_inspection_invariants(
        world_suffix in "[a-z0-9]{1,8}",
        seq in 1u64..=100_000u64,
        include_tick in any::<bool>(),
        screen_calls in 0u64..=500u64,
        fetch_calls in 0u64..=500u64,
        bundle_byte in any::<u8>(),
    ) {
        let (doc, offers) = build_doc_and_offers(include_tick);
        let denied = BTreeSet::new();
        let ctx = EvalContext {
            registry: &PROVIDER_REGISTRY,
            host_ceiling: &offers,
            client_offers: &offers,
            user_denied: &denied,
            release_digest: "sha256:rel-143357z",
        };
        let outcome = evaluate_requirements(&doc, &ctx);
        let world_id = format!("world-{world_suffix}");
        let specs = vec![
            "spec-z".to_owned(),
            "spec-a".to_owned(),
            "spec-a".to_owned(),
        ];

        let agr_a = SessionCapabilityAgreement::from_outcome(
            world_id.clone(),
            "sha256:rel-143357z",
            "terminal-http-scoped",
            &outcome,
            specs.clone(),
            Some([bundle_byte; 32]),
            seq,
        )
        .unwrap();
        let agr_b = SessionCapabilityAgreement::from_outcome(
            world_id,
            "sha256:rel-143357z",
            "terminal-http-scoped",
            &outcome,
            specs,
            Some([bundle_byte; 32]),
            seq,
        )
        .unwrap();

        prop_assert_eq!(agr_a.active_specializations.clone(), vec!["spec-a", "spec-z"]);
        prop_assert_eq!(agr_a.agreement_hash, agr_b.agreement_hash);
        prop_assert_eq!(agr_a.agreement_hash_hex().len(), 64);
        prop_assert!(agr_a.verify_integrity().is_ok());
        prop_assert!(agr_a.matches_peer(&agr_b).is_ok());
        prop_assert_eq!(agr_a.granted_optionals().len(), usize::from(include_tick));
        prop_assert_eq!(agr_a.absent_optionals().len(), usize::from(!include_tick));

        let mut counts = BTreeMap::new();
        counts.insert("Screen".to_owned(), screen_calls);
        counts.insert("http.fetch".to_owned(), fetch_calls);
        let inspection = SessionCapInspection {
            agreement: agr_a.clone(),
            invocation_counts: counts.clone(),
        };
        prop_assert!(inspection.verify().is_ok());

        // Recording an ungranted capability must fail inspection closed.
        counts.insert("clipboard.write".to_owned(), 1);
        let drift = SessionCapInspection {
            agreement: agr_a,
            invocation_counts: counts,
        };
        prop_assert!(matches!(
            drift.verify(),
            Err(InspectionError::UngrantedCapabilityInvoked { .. })
        ), "expected Err(InspectionError::UngrantedCapabilityInvoked)");
    }

    #[test]
    fn embed_coupling_viewport_vs_data_coupled_and_direction_invariants(
        chan_name in "[a-z][a-z0-9_]{1,10}",
        dir_idx in 0u8..3u8,
        child_has_fetch in any::<bool>(),
    ) {
        let host = CapabilityProfile::from_names(
            &PROVIDER_REGISTRY,
            &BTreeSet::from(["Screen".to_owned()]),
        );
        let mut child_names = BTreeSet::from(["Screen".to_owned()]);
        if child_has_fetch {
            child_names.insert("http.fetch".to_owned());
        }
        let child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &child_names);
        let waived = BTreeSet::new();

        prop_assert!(unannotated_names(&host, &PROVIDER_REGISTRY).is_empty());

        // Viewport-only embed keeps separate disclosures.
        let vp = evaluate_embed(&host, &child, &[], &waived, &PROVIDER_REGISTRY);
        prop_assert_eq!(vp.kind, EmbedKind::ViewportOnly);
        prop_assert!(matches!(vp.disclosure, EmbedDisclosure::Separate { .. }), "expected EmbedDisclosure::Separate");
        prop_assert!(vp.admitted());
        prop_assert!(vp.exfiltration_warnings.is_empty());

        let dir = match dir_idx {
            0 => CouplingDirection::HostToChild,
            1 => CouplingDirection::ChildToHost,
            _ => CouplingDirection::Both,
        };
        prop_assert_eq!(
            dir.carries_host_data(),
            matches!(dir, CouplingDirection::HostToChild | CouplingDirection::Both)
        );

        let coupled = evaluate_embed(
            &host,
            &child,
            &[EmbedChannel::new(&chan_name, dir)],
            &waived,
            &PROVIDER_REGISTRY,
        );
        prop_assert_eq!(coupled.kind, EmbedKind::DataCoupled);
        prop_assert!(matches!(coupled.disclosure, EmbedDisclosure::Union { .. }), "expected EmbedDisclosure::Union");
        prop_assert!(coupled.envelope_level >= coupled.host_reducer_level);
        prop_assert!(coupled.envelope_level >= coupled.child_level);
    }

    #[test]
    fn agreed_session_capabilities_drive_embed_profile_disclosure(
        seq in 1u64..=10_000u64,
        include_tick in any::<bool>(),
        chan_name in "[a-z]{2,8}",
    ) {
        let (doc, offers) = build_doc_and_offers(include_tick);
        let denied = BTreeSet::new();
        let ctx = EvalContext {
            registry: &PROVIDER_REGISTRY,
            host_ceiling: &offers,
            client_offers: &offers,
            user_denied: &denied,
            release_digest: "sha256:rel-143357z",
        };
        let outcome = evaluate_requirements(&doc, &ctx);
        let agr = SessionCapabilityAgreement::from_outcome(
            "world-embed",
            "sha256:rel-143357z",
            "desktop-embed",
            &outcome,
            Vec::new(),
            None,
            seq,
        )
        .unwrap();

        let granted_names: BTreeSet<String> = agr.granted.keys().cloned().collect();
        let child_profile = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &granted_names);
        let host_profile = CapabilityProfile::empty_pure();
        let waived = BTreeSet::new();

        let vp = evaluate_embed(&host_profile, &child_profile, &[], &waived, &PROVIDER_REGISTRY);
        let dc = evaluate_embed(
            &host_profile,
            &child_profile,
            &[EmbedChannel::new(&chan_name, CouplingDirection::HostToChild)],
            &waived,
            &PROVIDER_REGISTRY,
        );
        prop_assert_eq!(vp.kind, EmbedKind::ViewportOnly);
        prop_assert_eq!(dc.kind, EmbedKind::DataCoupled);
        prop_assert!(dc.envelope_level >= vp.host_reducer_level);
    }
}
