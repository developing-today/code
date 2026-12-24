//! Cross-module property-based audit tests for `cap_class`, `cap_expr`, and
//! `roc_cap_req`.
//!
//! Covers:
//! 1. `cap_class` / `resolve_cap_class` / `PROVIDER_REGISTRY.class_for_name`
//!    fail-closed `UNKNOWN_CAP_CLASS` resolution and `CLASS_NONE` uniqueness.
//! 2. `CapExpr` evaluation monotonicity, `user_denied` deny-wins precedence,
//!    and `agreement_digest_hex` determinism & sensitivity.
//! 3. `evaluate_requirements` optional-clause degradation (`is_degraded`),
//!    empty-choice fail-closed behavior, and `collect_referenced_caps`.
//! 4. `generate_cap_req` & `compose_capability_declarations` empty-surface
//!    pure-ABI rule and `AllOf` permutation invariance.
//! 5. `generate_cap_req` / `generate_cap_result` / `compose_capability_declarations`
//!    closed Roc union generation and fail-closed rejection of choice/scoped exprs.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use id_caps::cap_class::{
    CAP_CLASSES, CLASS_NONE, UNKNOWN_CAP_CLASS, cap_class, resolve_cap_class,
};
use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapOfferSet, CapRequirementsDoc, EvalContext, EvalOutcome,
    OptionalClause, ParamVal, ShortfallNode, ShortfallReason, collect_referenced_caps,
    evaluate_requirements,
};
use id_caps::roc_cap_req::{
    compose_capability_declarations, generate_cap_req, generate_cap_result,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};
use proptest::prelude::*;

const KNOWN_HOST_CAPS: [&str; 4] = ["time.now", "random.u64", "http.fetch", "kv.get"];

fn eval_ctx<'a>(
    host: &'a CapOfferSet,
    client: &'a CapOfferSet,
    denied: &'a BTreeSet<String>,
    release_digest: &'a str,
) -> EvalContext<'a> {
    EvalContext {
        registry: &PROVIDER_REGISTRY,
        host_ceiling: host,
        client_offers: client,
        user_denied: denied,
        release_digest,
    }
}

proptest! {
    #[test]
    fn cap_class_fail_closed_and_class_none_unique(
        suffix in "[a-z0-9_]{1,24}",
    ) {
        let non_disclosing: Vec<&str> = CAP_CLASSES
            .iter()
            .filter(|c| !c.disclosing())
            .map(|c| c.id)
            .collect();
        prop_assert_eq!(non_disclosing, vec![CLASS_NONE]);

        for class in CAP_CLASSES {
            prop_assert_eq!(cap_class(class.id), Some(class));
            prop_assert_eq!(resolve_cap_class(class.id), class);
        }

        let unknown_id = format!("xmod.unregistered.{suffix}");
        prop_assert_eq!(cap_class(&unknown_id), None);
        prop_assert_eq!(resolve_cap_class(&unknown_id), &UNKNOWN_CAP_CLASS);
        prop_assert_eq!(PROVIDER_REGISTRY.class_for_name(&unknown_id), &UNKNOWN_CAP_CLASS);
        prop_assert!(UNKNOWN_CAP_CLASS.disclosing());

        for name in KNOWN_HOST_CAPS {
            let resolved = PROVIDER_REGISTRY.class_for_name(name);
            prop_assert_ne!(resolved.id, UNKNOWN_CAP_CLASS.id);
        }
    }

    #[test]
    fn cap_expr_monotonicity_deny_wins_and_digest_binding(
        req_idx in 0usize..4usize,
        extra_idx in 0usize..4usize,
        digest_a in "[a-f0-9]{8,24}",
        digest_b in "[a-f0-9]{8,24}",
    ) {
        let req_cap = KNOWN_HOST_CAPS[req_idx];
        let extra_cap = KNOWN_HOST_CAPS[extra_idx];
        let doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::atom(req_cap),
            optional: vec![],
        };

        let host_base = CapOfferSet::from_names([req_cap]);
        let client_base = CapOfferSet::from_names([req_cap]);
        let empty_denied = BTreeSet::new();

        let out_base = evaluate_requirements(&doc, &eval_ctx(&host_base, &client_base, &empty_denied, &digest_a));
        prop_assert!(out_base.is_satisfied());
        prop_assert!(!out_base.is_degraded());

        // Widening offers never breaks satisfaction (monotonicity).
        let mut host_wide = host_base.clone();
        host_wide.insert(extra_cap);
        let mut client_wide = client_base.clone();
        client_wide.insert(extra_cap);
        let out_wide = evaluate_requirements(&doc, &eval_ctx(&host_wide, &client_wide, &empty_denied, &digest_a));
        prop_assert!(out_wide.is_satisfied());
        prop_assert_eq!(out_base.agreement_digest_hex(), out_wide.agreement_digest_hex());

        // Distinct release_digest changes agreement_digest.
        if digest_a != digest_b {
            let out_other = evaluate_requirements(&doc, &eval_ctx(&host_base, &client_base, &empty_denied, &digest_b));
            prop_assert_ne!(out_base.agreement_digest_hex(), out_other.agreement_digest_hex());
        }

        // User denial always overrides host + client offers.
        let mut denied = BTreeSet::new();
        denied.insert(req_cap.to_owned());
        let out_denied = evaluate_requirements(&doc, &eval_ctx(&host_wide, &client_wide, &denied, &digest_a));
        prop_assert!(!out_denied.is_satisfied());
        prop_assert_eq!(out_denied.agreement_digest_hex(), None);
        if let EvalOutcome::Unsatisfied { shortfall } = out_denied {
            prop_assert!(matches!(
                shortfall,
                ShortfallNode::Atom {
                    reason: ShortfallReason::DeniedByUser,
                    ..
                }
            ), "expected Atom");
        }
    }

    #[test]
    fn optional_clause_degradation_empty_choices_and_referenced_caps(
        opt_offered in any::<bool>(),
    ) {
        let doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::AllOf(vec![CapExpr::atom("time.now")]),
            optional: vec![OptionalClause {
                id: "opt-rng".to_owned(),
                expr: CapExpr::atom("random.u64"),
                degrade_note: Some("deterministic fallback".to_owned()),
            }],
        };

        let refs = collect_referenced_caps(&doc.required);
        prop_assert!(refs.contains("time.now"));

        let host = if opt_offered {
            CapOfferSet::from_names(["time.now", "random.u64"])
        } else {
            CapOfferSet::from_names(["time.now"])
        };
        let client = host.clone();
        let denied = BTreeSet::new();
        let outcome = evaluate_requirements(&doc, &eval_ctx(&host, &client, &denied, "sha256:test"));
        prop_assert!(outcome.is_satisfied());
        prop_assert_eq!(outcome.is_degraded(), !opt_offered);

        // Empty AnyOf and Prefer fail closed with EmptyChoice.
        for empty_expr in [CapExpr::AnyOf(vec![]), CapExpr::Prefer(vec![])] {
            let bad_doc = CapRequirementsDoc {
                schema_version: CAP_EXPR_SCHEMA_VERSION,
                required: empty_expr,
                optional: vec![],
            };
            let out = evaluate_requirements(&bad_doc, &eval_ctx(&host, &client, &denied, "sha256:test"));
            prop_assert!(!out.is_satisfied());
        }
    }

    #[test]
    fn roc_cap_req_empty_pure_abi_and_order_independence(
        swap_order in any::<bool>(),
    ) {
        let empty_doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::AllOf(vec![]),
            optional: vec![],
        };
        prop_assert_eq!(generate_cap_req(&empty_doc, PurityLevel::L1Pure).unwrap(), "");
        prop_assert_eq!(compose_capability_declarations(&empty_doc, PurityLevel::L1Pure).unwrap(), None);
        prop_assert!(generate_cap_req(&empty_doc, PurityLevel::UnscopedImpure).is_err());
        prop_assert!(compose_capability_declarations(&empty_doc, PurityLevel::UnscopedImpure).is_err());

        let pair_a = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::AllOf(vec![CapExpr::atom("time.now"), CapExpr::atom("random.u64")]),
            optional: vec![],
        };
        let pair_b = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::AllOf(if swap_order {
                vec![CapExpr::atom("random.u64"), CapExpr::atom("time.now")]
            } else {
                vec![CapExpr::atom("time.now"), CapExpr::atom("random.u64")]
            }),
            optional: vec![],
        };

        let decl_a = compose_capability_declarations(&pair_a, PurityLevel::UnscopedImpure)
            .unwrap()
            .unwrap();
        let decl_b = compose_capability_declarations(&pair_b, PurityLevel::UnscopedImpure)
            .unwrap()
            .unwrap();
        prop_assert_eq!(decl_a, decl_b);
    }

    #[test]
    fn roc_cap_req_and_result_tags_and_fail_closed_composition(
        include_random in any::<bool>(),
        param_val in "[a-z]{1,8}",
    ) {
        let mut atoms = vec![CapExpr::atom("time.now")];
        if include_random {
            atoms.push(CapExpr::atom("random.u64"));
        }
        let doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::AllOf(atoms),
            optional: vec![],
        };

        let req_src = generate_cap_req(&doc, PurityLevel::UnscopedImpure).unwrap();
        let res_src = generate_cap_result(&doc, PurityLevel::UnscopedImpure).unwrap();
        let composed = compose_capability_declarations(&doc, PurityLevel::UnscopedImpure)
            .unwrap()
            .unwrap();
        prop_assert_eq!(&composed.cap_req, &req_src);
        prop_assert_eq!(&composed.cap_result, &res_src);
        prop_assert!(req_src.contains("Req74696D652E6E6F77"));
        prop_assert!(res_src.contains("Got74696D652E6E6F77({ now : U64 })"), "condition must hold");
        prop_assert!(res_src.contains("Refused({ code : Str })"), "condition must hold");
        if include_random {
            prop_assert!(req_src.contains("Req72616E646F6D2E753634"));
            prop_assert!(res_src.contains("Got72616E646F6D2E753634({ value : U64 })"), "condition must hold");
        }

        // Scoped params fail closed in roc_cap_req.
        let mut params = BTreeMap::new();
        params.insert("scope".to_owned(), ParamVal::Str(param_val));
        let scoped_doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::atom_with_params("time.now", params),
            optional: vec![],
        };
        prop_assert!(generate_cap_req(&scoped_doc, PurityLevel::UnscopedImpure).is_err());

        // Choice expressions (AnyOf/Prefer) fail closed in roc_cap_req.
        let choice_doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::AnyOf(vec![CapExpr::atom("time.now")]),
            optional: vec![],
        };
        prop_assert!(compose_capability_declarations(&choice_doc, PurityLevel::UnscopedImpure).is_err());
    }
}
