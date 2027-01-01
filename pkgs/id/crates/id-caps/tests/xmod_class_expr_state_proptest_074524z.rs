//! Cross-module property-based tests for `cap_class`, `cap_expr`, and
//! `cap_state` (`20261224-074524z`).
//!
//! Verifies:
//! - `CAP_CLASSES` lookup completeness (`cap_class` / `resolve_cap_class`),
//!   `CLASS_NONE` non-disclosing property, and fail-closed `UNKNOWN_CAP_CLASS`
//!   resolution for unregistered class IDs and provider names.
//! - `CapExpr` depth/node_count structural bounds and `collect_referenced_caps`.
//! - `evaluate_requirements` satisfaction vs. `user_denied` refusal and
//!   `CapStateEvent::from_outcome` JSON round-trip + `cap_granted` agreement.

use std::collections::BTreeSet;

use id_caps::cap_class::{
    CAP_CLASSES, CLASS_NONE, UNKNOWN_CAP_CLASS, cap_class, resolve_cap_class,
};
use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapOfferSet, CapRequirementsDoc, EvalContext, EvalOutcome,
    ShortfallNode, ShortfallReason, collect_referenced_caps, evaluate_requirements,
    validate_requirements_doc,
};
use id_caps::cap_state::CapStateEvent;
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_unknown_cap_class_fails_closed_to_disclosing_unknown(
        suffix in "[a-z0-9]{1,16}",
    ) {
        let fake_class = format!("unknown.class.{suffix}");
        prop_assert_eq!(cap_class(&fake_class), None);
        let resolved = resolve_cap_class(&fake_class);
        prop_assert_eq!(resolved, &UNKNOWN_CAP_CLASS);
        prop_assert!(resolved.disclosing());

        let fake_cap = format!("unknown.provider.{suffix}");
        prop_assert_eq!(PROVIDER_REGISTRY.class_for_name(&fake_cap), &UNKNOWN_CAP_CLASS);
    }

    #[test]
    fn prop_cap_expr_eval_and_cap_state_json_roundtrip(
        indices in prop::collection::vec(0usize..128usize, 1..=4),
        deny_first in any::<bool>(),
        release_digest in "[0-9a-f]{16}",
    ) {
        let entries = PROVIDER_REGISTRY.entries();
        prop_assert!(!entries.is_empty());

        let selected: Vec<&'static str> = indices
            .iter()
            .map(|idx| entries[idx % entries.len()].name)
            .collect();
        let expr = CapExpr::AllOf(selected.iter().map(|&n| CapExpr::atom(n)).collect());
        prop_assert_eq!(expr.depth(), 2);
        prop_assert_eq!(expr.node_count(), 1 + selected.len());

        let expected_set: BTreeSet<String> = selected.iter().map(|&s| s.to_owned()).collect();
        prop_assert_eq!(collect_referenced_caps(&expr), expected_set.clone());

        let doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: expr,
            optional: Vec::new(),
        };
        prop_assert!(validate_requirements_doc(&doc).is_ok());

        let offer = CapOfferSet::from_names(selected.iter().copied());
        let mut user_denied = BTreeSet::new();
        if deny_first {
            user_denied.insert(selected[0].to_owned());
        }

        let ctx = EvalContext {
            registry: &PROVIDER_REGISTRY,
            host_ceiling: &offer,
            client_offers: &offer,
            user_denied: &user_denied,
            release_digest: &release_digest,
        };
        let outcome = evaluate_requirements(&doc, &ctx);

        if deny_first || expected_set.contains("RegistryProbe") {
            prop_assert_eq!(CapStateEvent::from_outcome(&outcome), None);
            let EvalOutcome::Unsatisfied {
                shortfall: ShortfallNode::AllOfFailed { children },
            } = &outcome else {
                prop_assert!(false, "required AllOf must report refused atoms");
                return Ok(());
            };
            let expected: Vec<_> = selected.iter().filter_map(|&name| {
                if name == "RegistryProbe" {
                    Some((name, ShortfallReason::UnknownCapability))
                } else if user_denied.contains(name) {
                    Some((name, ShortfallReason::DeniedByUser))
                } else {
                    None
                }
            }).collect();
            prop_assert_eq!(children.len(), expected.len());
            for (child, (name, refusal)) in children.iter().zip(expected) {
                let ShortfallNode::Atom { cap, reason, .. } = child else {
                    prop_assert!(false, "expected an atom refusal");
                    return Ok(());
                };
                prop_assert_eq!(cap.as_str(), name);
                prop_assert_eq!(*reason, refusal);
            }
        } else {
            prop_assert!(outcome.is_satisfied());
            prop_assert!(outcome.agreement_digest_hex().is_some());
            let Some(event) = CapStateEvent::from_outcome(&outcome) else {
                prop_assert!(false, "satisfied outcome must produce CapStateEvent");
                return Ok(());
            };
            let Ok(json) = event.to_json() else {
                prop_assert!(false, "CapStateEvent must serialize to JSON");
                return Ok(());
            };
            let Ok(parsed) = CapStateEvent::from_json(&json) else {
                prop_assert!(false, "CapStateEvent JSON must round-trip");
                return Ok(());
            };
            prop_assert_eq!(&parsed, &event);
            for name in &expected_set {
                prop_assert!(parsed.cap_granted(name));
            }
            prop_assert!(!parsed.cap_granted("unregistered.cap.never"));
        }
    }
}

#[test]
fn shipped_cap_classes_resolve_consistently() {
    for class in CAP_CLASSES {
        assert_eq!(cap_class(class.id), Some(class));
        assert_eq!(resolve_cap_class(class.id), class);
        if class.id == CLASS_NONE {
            assert!(!class.disclosing());
        } else {
            assert!(class.disclosing());
        }
    }
}
