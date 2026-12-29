//! Cross-module property-based invariants for `cap_profile`, `cap_expr`,
//! and `cap_agreement`
//! (Run 68, 2026-12-25T02:07:54Z, Refs #20785, Refs #4403).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_caps::cap_agreement::{
    ApprovalDecision, SessionCapabilityAgreement, SilentNarrowingPolicy, diff_agreements,
    evaluate_approval_policy,
};
use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapOfferSet, CapRequirementsDoc, EvalContext, EvalOutcome,
    OptionalClause, evaluate_requirements, validate_requirements_doc,
};
use id_caps::cap_profile::{CapName, TypedCapProfile};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn arb_cap_subset() -> impl Strategy<Value = Vec<&'static str>> {
    prop::sample::subsequence(
        vec![
            "Ui",
            "Line",
            "RocJson",
            "RocText",
            "layout.self",
            "time.now",
        ],
        1..=6,
    )
}

fn doc_from_caps(req: &[&str], opt: Option<&str>) -> CapRequirementsDoc {
    let required = if req.len() == 1 {
        CapExpr::atom(req[0])
    } else {
        CapExpr::AllOf(req.iter().map(|c| CapExpr::atom(*c)).collect())
    };
    let optional = opt
        .map(|cap| {
            vec![OptionalClause {
                id: "opt-1".to_owned(),
                expr: CapExpr::atom(cap),
                degrade_note: Some("optional capability".to_owned()),
            }]
        })
        .unwrap_or_default();
    CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required,
        optional,
    }
}

proptest! {
    #[test]
    fn typed_cap_profile_round_trips_doc_and_preserves_subset_order(
        req_a in arb_cap_subset(),
        req_b in arb_cap_subset(),
        opt_cap in prop::option::of(prop::sample::select(vec!["Ui", "Line", "RocJson", "time.now"])),
    ) {
        let doc_a = doc_from_caps(&req_a, opt_cap);
        validate_requirements_doc(&doc_a).expect("valid requirements doc");

        let prof_a = TypedCapProfile::from_doc(&doc_a).expect("valid typed profile");
        prop_assert_eq!(prof_a.to_doc(), doc_a);
        prop_assert_eq!(prof_a.has_optional(), opt_cap.is_some());
        for c in &req_a {
            let cap = CapName::parse(c).expect("catalog cap");
            prop_assert!(prof_a.contains(cap));
            prop_assert!(prof_a.required_names().contains(&cap));
        }

        let doc_b = doc_from_caps(&req_b, None);
        let prof_b = TypedCapProfile::from_doc(&doc_b).expect("valid profile b");
        prop_assert!(prof_a.is_subset_of(&prof_a));
        prop_assert_eq!(prof_a.names_not_in(&prof_b).is_empty(), prof_a.is_subset_of(&prof_b));

        // Unregistered capability name must fail closed in CapName::parse and TypedCapProfile::from_doc.
        prop_assert!(CapName::parse("not.a.catalog.cap").is_err());
        let bad_doc = doc_from_caps(&["not.a.catalog.cap"], None);
        prop_assert!(TypedCapProfile::from_doc(&bad_doc).is_err());
    }

    #[test]
    fn evaluate_requirements_and_session_agreement_enforce_integrity_and_peer_symmetry(
        req_caps in arb_cap_subset(),
        world_id in "[a-z][a-z0-9_-]{2,14}",
        agreed_at_seq in 0u64..10_000u64,
        deny_first in any::<bool>(),
    ) {
        let doc = doc_from_caps(&req_caps, Some("Line"));
        let all_offers = CapOfferSet::from_names([
            "Ui",
            "Line",
            "RocJson",
            "RocText",
            "layout.self",
            "time.now",
        ]);
        let mut denied = BTreeSet::new();
        if deny_first {
            denied.insert(req_caps[0].to_owned());
        }
        let ctx = EvalContext {
            registry: &PROVIDER_REGISTRY,
            host_ceiling: &all_offers,
            client_offers: &all_offers,
            user_denied: &denied,
            release_digest: "blake3:3333333333333333333333333333333333333333333333333333333333333333",
        };
        let outcome = evaluate_requirements(&doc, &ctx);

        if deny_first {
            prop_assert!(matches!(outcome, EvalOutcome::Unsatisfied { .. }), "expected Unsatisfied");
            prop_assert!(
                SessionCapabilityAgreement::from_outcome(
                    &world_id,
                    ctx.release_digest,
                    "roc-gemini",
                    &outcome,
                    vec![],
                    None,
                    agreed_at_seq,
                )
                .is_err()
            );
        } else {
            let ag1 = SessionCapabilityAgreement::from_outcome(
                &world_id,
                ctx.release_digest,
                "roc-gemini",
                &outcome,
                vec![],
                None,
                agreed_at_seq,
            )
            .expect("satisfied agreement");
            let ag2 = SessionCapabilityAgreement::from_outcome(
                &world_id,
                ctx.release_digest,
                "roc-gemini",
                &outcome,
                vec![],
                None,
                agreed_at_seq,
            )
            .expect("peer agreement");

            ag1.verify_integrity().expect("integrity valid");
            ag1.matches_peer(&ag2).expect("identical peers match");
            prop_assert_eq!(ag1.compute_hash(), ag2.compute_hash());
            prop_assert_eq!(ag1.canonical_bytes(), ag2.canonical_bytes());

            // Tampering world_id breaks integrity verification fail-closed.
            let mut tampered = ag1.clone();
            tampered.world_id.push_str("-tampered");
            prop_assert!(tampered.verify_integrity().is_err());

            // Identical agreement diff is equivalent: `cap_diffs` carries one
            // `Unchanged` entry per granted cap (cap_agreement.rs
            // `diff_grant_maps`), so equivalence — not emptiness — is the
            // current contract, and it auto-approves under SilentNarrowingPolicy.
            let diff = diff_agreements(&ag1, &ag2, Some(&PROVIDER_REGISTRY));
            prop_assert!(diff.is_equivalent());
            let decision = evaluate_approval_policy(
                &ag1,
                &ag2,
                Some(&doc),
                Some(&doc),
                Some(&PROVIDER_REGISTRY),
                &SilentNarrowingPolicy::default(),
            );
            prop_assert!(matches!(decision, ApprovalDecision::AutoApproveEquivalent { .. }), "expected AutoApproveEquivalent");
        }
    }
}
