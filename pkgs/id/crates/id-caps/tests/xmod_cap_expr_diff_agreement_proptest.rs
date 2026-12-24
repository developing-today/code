//! Cross-module property-based test suite: `cap_expr` x `cap_diff` x `cap_agreement`.
//!
//! Verifies end-to-end capability evaluation, deterministic agreement hashing,
//! disclosure message-set monotonicity, silent-narrowing approval policy, and
//! fail-closed tamper rejection across arbitrary subsets of registered capabilities.

use std::collections::BTreeSet;

use id_caps::cap_agreement::{
    SessionCapabilityAgreement, SilentNarrowingPolicy, diff_agreements,
    evaluate_approval_policy,
};
use id_caps::cap_diff;
use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapOfferSet, CapRequirementsDoc, EvalContext,
    evaluate_requirements,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn registered_cap_names() -> Vec<&'static str> {
    PROVIDER_REGISTRY
        .entries()
        .iter()
        .map(|m| m.name)
        .take(12)
        .collect()
}

fn arb_cap_subset() -> impl Strategy<Value = Vec<&'static str>> {
    let names = registered_cap_names();
    let len = names.len();
    prop::collection::btree_set(0..len, 0..=4).prop_map(move |idxs| {
        let pool = registered_cap_names();
        idxs.into_iter().map(|i| pool[i]).collect()
    })
}

proptest! {
    #[test]
    fn cap_expr_to_agreement_integrity_and_self_equivalence_hold(
        caps in arb_cap_subset(),
        seq in 1u64..10_000,
    ) {
        let required = CapExpr::AllOf(caps.iter().copied().map(CapExpr::atom).collect());
        let doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required,
            optional: Vec::new(),
        };
        let offers = CapOfferSet::from_names(caps.iter().copied());
        let denied = BTreeSet::new();
        let ctx = EvalContext {
            registry: &PROVIDER_REGISTRY,
            host_ceiling: &offers,
            client_offers: &offers,
            user_denied: &denied,
            release_digest: "sha256:test-release-digest",
        };

        let outcome = evaluate_requirements(&doc, &ctx);
        prop_assert!(outcome.is_satisfied());

        let agreement_res = SessionCapabilityAgreement::from_outcome(
            "world-alpha",
            "sha256:test-release-digest",
            "web-wasm",
            &outcome,
            Vec::new(),
            None,
            seq,
        );
        prop_assert!(agreement_res.is_ok());
        if let Ok(agreement) = agreement_res {
            prop_assert_eq!(agreement.verify_integrity(), Ok(()));
            prop_assert_eq!(agreement.matches_peer(&agreement), Ok(()));

            // Self-diff is strictly equivalent and auto-approved under default policy
            let diff = diff_agreements(&agreement, &agreement, None);
            prop_assert!(diff.is_equivalent());
            prop_assert!(!diff.has_widening());
            prop_assert!(!diff.has_narrowing());

            let decision = evaluate_approval_policy(
                &agreement,
                &agreement,
                Some(&doc),
                Some(&doc),
                Some(&PROVIDER_REGISTRY),
                &SilentNarrowingPolicy::default(),
            );
            prop_assert!(decision.is_auto_approved());

            // Disclosure message set agrees with cap_diff::compare self-diff (no prompt trigger)
            let msg_set = agreement.disclosure_message_set(&PROVIDER_REGISTRY);
            let self_cap_diff = cap_diff::compare(&msg_set, &msg_set);
            prop_assert!(!self_cap_diff.triggers());
        }
    }

    #[test]
    fn narrowing_subset_never_widens_and_tampered_agreement_fails_closed(
        base_caps in arb_cap_subset(),
        drop_mask in any::<u16>(),
    ) {
        let narrow_caps: Vec<&'static str> = base_caps
            .iter()
            .enumerate()
            .filter(|(i, _)| ((drop_mask >> (*i % 16)) & 1) == 0)
            .map(|(_, &c)| c)
            .collect();

        let base_doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::AllOf(base_caps.iter().copied().map(CapExpr::atom).collect()),
            optional: Vec::new(),
        };
        let narrow_doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::AllOf(narrow_caps.iter().copied().map(CapExpr::atom).collect()),
            optional: Vec::new(),
        };

        let offers = CapOfferSet::from_names(base_caps.iter().copied());
        let denied = BTreeSet::new();
        let ctx = EvalContext {
            registry: &PROVIDER_REGISTRY,
            host_ceiling: &offers,
            client_offers: &offers,
            user_denied: &denied,
            release_digest: "sha256:narrow-test",
        };

        let base_out = evaluate_requirements(&base_doc, &ctx);
        let narrow_out = evaluate_requirements(&narrow_doc, &ctx);
        prop_assert!(base_out.is_satisfied());
        prop_assert!(narrow_out.is_satisfied());

        if let (Ok(base_ag), Ok(narrow_ag)) = (
            SessionCapabilityAgreement::from_outcome(
                "world-beta",
                "sha256:narrow-test",
                "web-wasm",
                &base_out,
                Vec::new(),
                None,
                1,
            ),
            SessionCapabilityAgreement::from_outcome(
                "world-beta",
                "sha256:narrow-test",
                "web-wasm",
                &narrow_out,
                Vec::new(),
                None,
                2,
            ),
        ) {
            let diff = diff_agreements(&base_ag, &narrow_ag, None);
            prop_assert!(!diff.has_widening());
            prop_assert!(diff.is_strictly_narrower_or_equal());

            // Tampering with release_digest invalidates integrity and blocks auto-approval
            let mut tampered = narrow_ag;
            tampered.release_digest = "sha256:tampered".to_owned();
            prop_assert!(tampered.verify_integrity().is_err());

            let tampered_decision = evaluate_approval_policy(
                &base_ag,
                &tampered,
                None,
                None,
                Some(&PROVIDER_REGISTRY),
                &SilentNarrowingPolicy::default(),
            );
            prop_assert!(!tampered_decision.is_auto_approved());
        }
    }
}
