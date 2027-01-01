//! Cross-module property-based tests for `cap_agreement`, `cap_class`, and
//! `cap_expr` invariants in `id-caps`.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::cap_agreement::{
    ParamChangeDirection, SessionCapabilityAgreement, compare_param, diff_agreements,
};
use id_caps::cap_class::{CAP_CLASSES, CLASS_UNKNOWN, cap_class, resolve_cap_class};
use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapOfferSet, CapRequirementsDoc, EvalContext, EvalOutcome,
    MAX_EXPR_DEPTH, ParamVal, collect_referenced_caps, evaluate_requirements,
    validate_requirements_doc,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn catalog_name_strategy() -> impl Strategy<Value = &'static str> {
    let names: Vec<&'static str> = PROVIDER_REGISTRY
        .entries()
        .iter()
        .map(|entry| entry.name)
        .collect();
    proptest::sample::select(names)
}

fn non_empty_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,24}".prop_map(String::from)
}

proptest! {
    #[test]
    fn cap_class_table_and_registry_resolve_consistently(
        idx in 0..CAP_CLASSES.len(),
        unknown_suffix in "[a-z0-9]{4,16}",
        cap_name in catalog_name_strategy(),
    ) {
        let entry = &CAP_CLASSES[idx];
        prop_assert_eq!(cap_class(entry.id), Some(entry));
        prop_assert_eq!(resolve_cap_class(entry.id).id, entry.id);

        let bogus = format!("bogus.unregistered.{unknown_suffix}");
        prop_assert!(cap_class(&bogus).is_none());
        prop_assert_eq!(resolve_cap_class(&bogus).id, CLASS_UNKNOWN);

        let resolved = PROVIDER_REGISTRY.class_for_name(cap_name);
        prop_assert!(!resolved.id.is_empty());
    }

    #[test]
    fn cap_expr_depth_limit_and_referenced_caps_invariants(
        caps in proptest::collection::vec(catalog_name_strategy(), 1..=6),
        excess_depth in 1usize..=4,
    ) {
        let expected: BTreeSet<String> = caps.iter().map(|c| (*c).to_owned()).collect();
        let expr = CapExpr::AllOf(caps.iter().map(|c| CapExpr::atom(*c)).collect());
        prop_assert_eq!(collect_referenced_caps(&expr), expected);
        prop_assert_eq!(expr.depth(), 2);
        prop_assert_eq!(expr.node_count(), 1 + caps.len());

        let mut deep = CapExpr::atom(caps[0]);
        for _ in 0..(MAX_EXPR_DEPTH + excess_depth) {
            deep = CapExpr::AllOf(vec![deep]);
        }
        prop_assert!(deep.depth() > MAX_EXPR_DEPTH);

        let doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: deep,
            optional: Vec::new(),
        };
        prop_assert!(validate_requirements_doc(&doc).is_err());

        let offers = CapOfferSet::from_names(caps.iter().copied());
        let denied = BTreeSet::new();
        let ctx = EvalContext {
            registry: &PROVIDER_REGISTRY,
            host_ceiling: &offers,
            client_offers: &offers,
            user_denied: &denied,
            release_digest: "sha256:test-release",
        };
        prop_assert!(!evaluate_requirements(&doc, &ctx).is_satisfied());
    }

    #[test]
    fn cap_agreement_from_outcome_integrity_and_self_diff(
        caps in proptest::collection::vec(catalog_name_strategy(), 1..=4),
        world_id in non_empty_id_strategy(),
        release_digest in non_empty_id_strategy(),
        client_platform in non_empty_id_strategy(),
        agreed_at_seq in any::<u64>(),
    ) {
        let doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::AllOf(caps.iter().map(|c| CapExpr::atom(*c)).collect()),
            optional: Vec::new(),
        };
        let offers = CapOfferSet::from_names(caps.iter().copied());
        let empty_denied = BTreeSet::new();
        let ctx = EvalContext {
            registry: &PROVIDER_REGISTRY,
            host_ceiling: &offers,
            client_offers: &offers,
            user_denied: &empty_denied,
            release_digest: &release_digest,
        };

        let outcome_a = evaluate_requirements(&doc, &ctx);
        let outcome_b = evaluate_requirements(&doc, &ctx);
        prop_assert_eq!(&outcome_a, &outcome_b);
        // The registry-only probe is present under --all-features, but a
        // client cannot form an agreement granting it.
        let has_probe = caps.contains(&"RegistryProbe");
        prop_assert_eq!(outcome_a.is_satisfied(), !has_probe);

        let agreement = SessionCapabilityAgreement::from_outcome(
            world_id.clone(),
            release_digest.clone(),
            client_platform.clone(),
            &outcome_a,
            Vec::new(),
            None,
            agreed_at_seq,
        );
        if has_probe {
            let EvalOutcome::Unsatisfied { shortfall } = &outcome_a else {
                prop_assert!(false, "probe must have a structured refusal");
                return Ok(());
            };
            let Err(id_caps::cap_agreement::SessionAgreementError::Unsatisfied(refusal)) = &agreement else {
                prop_assert!(false, "probe cannot produce an agreement");
                return Ok(());
            };
            prop_assert_eq!(refusal.shortfall.as_ref(), Some(shortfall));
        } else {
            prop_assert!(agreement.is_ok());
        }
        if let Ok(ag) = agreement {
            prop_assert!(ag.verify_integrity().is_ok());
            prop_assert!(ag.matches_peer(&ag).is_ok());
            prop_assert_eq!(ag.agreement_hash_hex().len(), 64);

            let diff = diff_agreements(&ag, &ag, Some(&PROVIDER_REGISTRY));
            prop_assert!(diff.is_equivalent());
            prop_assert!(!diff.has_widening());
            prop_assert!(!diff.has_narrowing());
        }

        // Empty world_id fails closed.
        let empty_world = SessionCapabilityAgreement::from_outcome(
            "   ",
            release_digest,
            client_platform,
            &outcome_a,
            Vec::new(),
            None,
            agreed_at_seq,
        );
        prop_assert!(empty_world.is_err());

        // Denying a required capability fails closed and cannot form an agreement.
        let mut denied_one = BTreeSet::new();
        denied_one.insert(caps[0].to_owned());
        let denied_ctx = EvalContext {
            registry: &PROVIDER_REGISTRY,
            host_ceiling: &offers,
            client_offers: &offers,
            user_denied: &denied_one,
            release_digest: "sha256:denied",
        };
        let denied_outcome = evaluate_requirements(&doc, &denied_ctx);
        prop_assert!(matches!(denied_outcome, EvalOutcome::Unsatisfied { .. }), "expected Unsatisfied");
        prop_assert!(
            SessionCapabilityAgreement::from_outcome(
                world_id,
                "sha256:denied",
                "web",
                &denied_outcome,
                Vec::new(),
                None,
                agreed_at_seq,
            )
            .is_err()
        );
    }

    #[test]
    fn compare_param_upper_bound_monotonicity_and_fail_closed_unknowns(
        a in 1i64..=1_000_000,
        b in 1i64..=1_000_000,
        unknown_key in "[a-z_]{4,16}",
    ) {
        let va = ParamVal::Int(a);
        let vb = ParamVal::Int(b);
        let dir = compare_param("http.fetch", "max_bytes", Some(&va), Some(&vb));
        if a == b {
            prop_assert_eq!(dir, ParamChangeDirection::Unchanged);
        } else if b < a {
            prop_assert_eq!(dir, ParamChangeDirection::Narrowed);
        } else {
            prop_assert_eq!(dir, ParamChangeDirection::Widened);
        }

        let bogus_key = format!("unknown_{unknown_key}");
        if a != b {
            prop_assert_eq!(
                compare_param("http.fetch", &bogus_key, Some(&va), Some(&vb)),
                ParamChangeDirection::Sideways
            );
            prop_assert_eq!(
                compare_param("bogus.cap", "max_bytes", Some(&va), Some(&vb)),
                ParamChangeDirection::Sideways
            );
        }

        let mut params = BTreeMap::new();
        params.insert("max_bytes".to_owned(), va);
        let atom = CapExpr::atom_with_params("http.fetch", params);
        prop_assert_eq!(atom.depth(), 1);
        prop_assert_eq!(atom.node_count(), 1);
    }
}
