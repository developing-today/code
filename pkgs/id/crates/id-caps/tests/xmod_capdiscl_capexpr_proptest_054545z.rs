//! Cross-module property-based tests for `cap_disclosure` and `cap_expr`.
//!
//! Run telemetry:
//! - Active Model: Gemini (the runtime exposes only the generic name Gemini)
//! - Timestamp (UTC): 2026-12-25T05:45:45Z
//! - Timestamp (America/Chicago): 2026-12-24T23:45:45-06:00
//! - Seed: `Gemini|2026-12-25T05:45:45Z|2026-12-24T23:45:45-06:00`
//! - Refs #4403, Refs #25105

use std::collections::{BTreeMap, BTreeSet};

use id_caps::cap_disclosure::{
    CapabilityDisclosure, DisclosureError, ReleaseAuditTarget, ReleaseCapabilityDisclosure,
};
use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapExprParseError, CapOfferSet, CapRequirementsDoc,
    EvalContext, MAX_EXPR_DEPTH, MAX_EXPR_NODES, MAX_OPTIONAL_CLAUSES, OptionalClause, ParamVal,
    collect_referenced_caps, evaluate_requirements, validate_requirements_doc,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn known_cap_name() -> impl Strategy<Value = String> {
    let names: Vec<String> = PROVIDER_REGISTRY
        .ordered_names()
        .into_iter()
        .map(|n| n.to_owned())
        .filter(|n| n != "RegistryProbe")
        .collect();
    prop::sample::select(names)
}

fn unknown_cap_name() -> impl Strategy<Value = String> {
    "[a-z]{3,10}_unknown_cap_[0-9]{1,4}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn param_val_accessors_and_type_names_are_mutually_exclusive(
        s in "[a-zA-Z0-9_-]{0,24}",
        n in any::<i64>(),
        b in any::<bool>(),
        list in prop::collection::vec("[a-z0-9]{1,8}", 0..5),
    ) {
        let vs = ParamVal::Str(s.clone());
        prop_assert_eq!(vs.as_str(), Some(s.as_str()));
        prop_assert_eq!(vs.as_i64(), None);
        prop_assert_eq!(vs.as_bool(), None);
        prop_assert_eq!(vs.as_str_list(), None);
        prop_assert_eq!(vs.type_name(), "string");

        let vi = ParamVal::Int(n);
        prop_assert_eq!(vi.as_str(), None);
        prop_assert_eq!(vi.as_i64(), Some(n));
        prop_assert_eq!(vi.as_bool(), None);
        prop_assert_eq!(vi.as_str_list(), None);
        prop_assert_eq!(vi.type_name(), "integer");

        let vb = ParamVal::Bool(b);
        prop_assert_eq!(vb.as_str(), None);
        prop_assert_eq!(vb.as_i64(), None);
        prop_assert_eq!(vb.as_bool(), Some(b));
        prop_assert_eq!(vb.as_str_list(), None);
        prop_assert_eq!(vb.type_name(), "boolean");

        let vl = ParamVal::StrList(list.clone());
        prop_assert_eq!(vl.as_str(), None);
        prop_assert_eq!(vl.as_i64(), None);
        prop_assert_eq!(vl.as_bool(), None);
        prop_assert_eq!(vl.as_str_list(), Some(list.as_slice()));
        prop_assert_eq!(vl.type_name(), "string_list");
    }

    #[test]
    fn cap_expr_depth_nodes_and_referenced_caps_match_structure(
        caps in prop::collection::vec(known_cap_name(), 1..8),
    ) {
        let atoms: Vec<CapExpr> = caps.iter().cloned().map(CapExpr::atom).collect();
        let expr = CapExpr::AllOf(atoms);
        prop_assert!(!expr.is_atom());
        prop_assert!(!expr.is_trivial());
        prop_assert_eq!(expr.depth(), 2);
        prop_assert_eq!(expr.node_count(), 1 + caps.len());

        let expected: BTreeSet<String> = caps.into_iter().collect();
        let collected = collect_referenced_caps(&expr);
        prop_assert_eq!(&collected, &expected);

        let borrowed: BTreeSet<String> = expr.referenced_caps().into_iter().map(str::to_owned).collect();
        prop_assert_eq!(borrowed, expected);
    }

    #[test]
    fn validate_rejects_unsupported_schema_and_excess_depth(
        bad_ver in (CAP_EXPR_SCHEMA_VERSION + 1)..(CAP_EXPR_SCHEMA_VERSION + 50),
        extra_depth in 1usize..4,
        cap in known_cap_name(),
    ) {
        let bad_schema = CapRequirementsDoc {
            schema_version: bad_ver,
            required: CapExpr::atom(cap.clone()),
            optional: Vec::new(),
        };
        prop_assert_eq!(
            validate_requirements_doc(&bad_schema),
            Err(CapExprParseError::UnsupportedSchemaVersion(bad_ver))
        );

        let mut deep = CapExpr::atom(cap);
        for _ in 0..(MAX_EXPR_DEPTH + extra_depth) {
            deep = CapExpr::AllOf(vec![deep]);
        }
        let deep_doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: deep,
            optional: Vec::new(),
        };
        let res = validate_requirements_doc(&deep_doc);
        prop_assert!(matches!(res, Err(CapExprParseError::DepthLimitExceeded { .. })), "expected DepthLimitExceeded");
    }

    #[test]
    fn validate_rejects_excess_optional_clauses_and_duplicate_ids(
        cap in known_cap_name(),
        dup_id in "[a-z][a-z0-9_]{2,12}",
    ) {
        let dup_doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::AllOf(Vec::new()),
            optional: vec![
                OptionalClause {
                    id: dup_id.clone(),
                    expr: CapExpr::atom(cap.clone()),
                    degrade_note: None,
                },
                OptionalClause {
                    id: dup_id.clone(),
                    expr: CapExpr::atom(cap.clone()),
                    degrade_note: Some("fallback".to_owned()),
                },
            ],
        };
        prop_assert_eq!(
            validate_requirements_doc(&dup_doc),
            Err(CapExprParseError::DuplicateOptionalId(dup_id))
        );

        let too_many: Vec<OptionalClause> = (0..=MAX_OPTIONAL_CLAUSES)
            .map(|idx| OptionalClause {
                id: format!("opt_{idx}"),
                expr: CapExpr::atom(cap.clone()),
                degrade_note: None,
            })
            .collect();
        let many_doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::AllOf(Vec::new()),
            optional: too_many,
        };
        prop_assert!(matches!(
            validate_requirements_doc(&many_doc),
            Err(CapExprParseError::TooManyOptionalClauses { count, max })
                if count == MAX_OPTIONAL_CLAUSES + 1 && max == MAX_OPTIONAL_CLAUSES
        ), "expected TooManyOptionalClauses");
    }

    #[test]
    fn expr_evaluation_and_disclosure_respect_denials_and_unknown_caps(
        caps in prop::collection::btree_set(known_cap_name(), 1..5),
        unknown in unknown_cap_name(),
        release_bytes in any::<[u8; 32]>(),
        program_bytes in any::<[u8; 32]>(),
    ) {
        let req_expr = CapExpr::AllOf(caps.iter().cloned().map(CapExpr::atom).collect());
        prop_assert!(req_expr.node_count() <= MAX_EXPR_NODES);

        let doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: req_expr,
            optional: Vec::new(),
        };
        prop_assert!(validate_requirements_doc(&doc).is_ok());

        let offers = CapOfferSet::from_owned_names(caps.iter().cloned());
        let empty_denied = BTreeSet::new();
        let ctx_ok = EvalContext {
            registry: &PROVIDER_REGISTRY,
            host_ceiling: &offers,
            client_offers: &offers,
            user_denied: &empty_denied,
            release_digest: "0000000000000000000000000000000000000000000000000000000000000000",
        };
        let outcome_ok = evaluate_requirements(&doc, &ctx_ok);
        prop_assert!(outcome_ok.is_satisfied());
        prop_assert!(outcome_ok.agreement_digest_hex().is_some());

        // Denying any required capability must fail satisfaction.
        if let Some(first_cap) = caps.iter().next() {
            let mut denied = BTreeSet::new();
            denied.insert(first_cap.clone());
            let ctx_denied = EvalContext {
                registry: &PROVIDER_REGISTRY,
                host_ceiling: &offers,
                client_offers: &offers,
                user_denied: &denied,
                release_digest: "0000000000000000000000000000000000000000000000000000000000000000",
            };
            let outcome_denied = evaluate_requirements(&doc, &ctx_denied);
            prop_assert!(!outcome_denied.is_satisfied());
        }

        // Known requested caps with no scan produce an Unknown disclosure.
        let disc = CapabilityDisclosure::from_scan(caps.clone(), None);
        prop_assert!(disc.is_ok());
        if let Ok(d) = disc {
            prop_assert!(d.is_unknown());
            prop_assert!(!d.is_certified());
            prop_assert_eq!(d.state_name(), "unknown");
            prop_assert_eq!(d.requested_caps(), &caps);
            prop_assert_eq!(d.certified_used(), None);
            prop_assert_eq!(d.requested_not_observed(), None);
        }

        // Release-bound disclosure with no scan preserves target hashes and no analyzer digest.
        let target = ReleaseAuditTarget {
            release: release_bytes,
            program: program_bytes,
        };
        let rel = ReleaseCapabilityDisclosure::from_bound_scan(target, caps.clone(), None);
        prop_assert!(rel.is_ok());
        if let Ok(r) = rel {
            prop_assert_eq!(r.release_blake3().len(), 64);
            prop_assert_eq!(r.program_blake3().len(), 64);
            prop_assert_eq!(r.analyzer_blake3(), None);
            prop_assert!(r.disclosure().is_unknown());
        }

        // Injecting an unregistered capability into requested caps fails closed.
        let mut with_unknown = caps;
        with_unknown.insert(unknown.clone());
        let err = CapabilityDisclosure::from_scan(with_unknown, None);
        prop_assert!(matches!(
            err,
            Err(DisclosureError::UnknownRequested(ref set)) if set.contains(&unknown)
        ));
    }

    #[test]
    fn cap_offer_set_with_param_preserves_values(
        cap in known_cap_name(),
        key in "[a-z][a-z0-9_]{1,12}",
        val in any::<i64>(),
    ) {
        let offers = CapOfferSet::new().with_param(cap.clone(), key.clone(), ParamVal::Int(val));
        prop_assert!(offers.contains(&cap));
        let params = offers.params_for(&cap);
        prop_assert_eq!(params.and_then(|m| m.get(&key)), Some(&ParamVal::Int(val)));
        let atom = CapExpr::atom_with_params(
            cap.clone(),
            BTreeMap::from([(key, ParamVal::Int(val))]),
        );
        prop_assert!(atom.is_atom());
        prop_assert_eq!(atom.depth(), 1);
        prop_assert_eq!(atom.node_count(), 1);
    }
}
