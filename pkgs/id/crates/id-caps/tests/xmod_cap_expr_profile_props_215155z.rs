//! Cross-module property tests for `cap_expr`, `cap_profile`, and `cap_state`
//! typed capability expression validation, subset monotonicity, evaluation,
//! user-denial enforcement, and canonical JSON state round-trips.
//!
//! Producer Run 64 (`2026-12-24T21:51:55Z` / `2026-12-24T15:51:55-06:00`),
//! Rank #2 slice (`cap_expr × cap_profile × cap_state`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapOfferSet, CapRequirementsDoc, EvalContext, MAX_EXPR_DEPTH,
    MAX_OPTIONAL_CLAUSES, OptionalClause, ShortfallReason, evaluate_requirements,
    validate_requirements_doc,
};
use id_caps::cap_profile::{CapName, CapProfileError, TypedCapProfile};
use id_caps::cap_state::{CAP_STATE_KIND, CAP_STATE_VERSION, CapStateEvent};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

const CANONICAL_CAPS: [&str; 4] = [
    "time.now",
    "http.fetch",
    "fs.sandbox.read",
    "fs.sandbox.write",
];

fn eval_doc(
    doc: &CapRequirementsDoc,
    host: &CapOfferSet,
    client: &CapOfferSet,
    denied: &BTreeSet<String>,
) -> id_caps::cap_expr::EvalOutcome {
    let ctx = EvalContext {
        registry: &PROVIDER_REGISTRY,
        host_ceiling: host,
        client_offers: client,
        user_denied: denied,
        release_digest: "sha256:r64-cap-expr-profile-state",
    };
    evaluate_requirements(doc, &ctx)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `TypedCapProfile::from_doc` <-> `to_doc` round-trips cleanly and
    /// preserves subset monotonicity between required-only and extended profiles.
    #[test]
    fn typed_cap_profile_doc_roundtrip_and_subset_monotonicity(
        req_mask in 1u8..=15,
        opt_idx in 0usize..4,
    ) {
        let mut req_atoms = Vec::new();
        for (i, name) in CANONICAL_CAPS.iter().enumerate() {
            if (req_mask & (1u8 << i)) != 0 {
                req_atoms.push(CapExpr::atom(*name));
            }
        }
        let required = if req_atoms.len() == 1 {
            req_atoms.remove(0)
        } else {
            CapExpr::AllOf(req_atoms)
        };

        let base_doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: required.clone(),
            optional: Vec::new(),
        };
        let ext_doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required,
            optional: vec![OptionalClause {
                id: "opt-extra".to_owned(),
                expr: CapExpr::atom(CANONICAL_CAPS[opt_idx]),
                degrade_note: Some("optional degradation".to_owned()),
            }],
        };

        prop_assert!(validate_requirements_doc(&base_doc).is_ok());
        prop_assert!(validate_requirements_doc(&ext_doc).is_ok());

        let base_profile = TypedCapProfile::from_doc(&base_doc).unwrap();
        let ext_profile = TypedCapProfile::from_doc(&ext_doc).unwrap();

        prop_assert!(base_profile.is_subset_of(&ext_profile));
        prop_assert!(base_profile.names_not_in(&ext_profile).is_empty());
        prop_assert!(ext_profile.has_optional());
        prop_assert!(ext_profile.optional_clause("opt-extra").is_some());

        // Round-trip back to CapRequirementsDoc and re-parse into TypedCapProfile.
        let roundtripped = TypedCapProfile::from_doc(&ext_profile.to_doc()).unwrap();
        prop_assert_eq!(roundtripped.names(), ext_profile.names());
        prop_assert_eq!(roundtripped.required_names(), ext_profile.required_names());
        prop_assert_eq!(roundtripped.optional_names(), ext_profile.optional_names());
    }

    /// Unknown or malformed capability names are always refused by `CapName::parse`
    /// and `TypedCapProfile::from_doc`.
    #[test]
    fn typed_cap_profile_rejects_unknown_capability_names(
        suffix in "[a-z0-9]{1,12}",
    ) {
        let bogus = format!("unknown.cap.{suffix}");
        prop_assert_eq!(
            CapName::parse(&bogus),
            Err(CapProfileError::UnknownCapability {
                name: bogus.clone()
            })
        );

        let doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::atom(bogus.clone()),
            optional: Vec::new(),
        };
        prop_assert_eq!(
            TypedCapProfile::from_doc(&doc),
            Err(CapProfileError::UnknownCapability { name: bogus })
        );
    }

    /// Evaluating a `TypedCapProfile`-validated `CapRequirementsDoc` under
    /// varying offers and user-denials produces consistent `CapStateEvent`s
    /// that round-trip losslessly through JSON.
    #[test]
    fn cap_expr_evaluation_and_cap_state_event_json_roundtrip(
        offer_opt in any::<bool>(),
        deny_opt in any::<bool>(),
        deny_req in any::<bool>(),
    ) {
        let doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::atom("time.now"),
            optional: vec![OptionalClause {
                id: "cache-write".to_owned(),
                expr: CapExpr::atom("fs.sandbox.write"),
                degrade_note: Some("Runs without local cache.".to_owned()),
            }],
        };
        let profile = TypedCapProfile::from_doc(&doc).unwrap();
        let validated_doc = profile.to_doc();

        let mut host = CapOfferSet::from_names(["time.now"]);
        if offer_opt {
            host.insert("fs.sandbox.write");
        }
        let mut denied = BTreeSet::new();
        if deny_opt {
            denied.insert("fs.sandbox.write".to_owned());
        }
        if deny_req {
            denied.insert("time.now".to_owned());
        }

        let outcome = eval_doc(&validated_doc, &host, &host, &denied);
        if deny_req {
            prop_assert!(!outcome.is_satisfied());
            prop_assert!(CapStateEvent::from_outcome(&outcome).is_none());
        } else {
            prop_assert!(outcome.is_satisfied());
            let event = CapStateEvent::from_outcome(&outcome).unwrap();
            prop_assert_eq!(event.kind.as_str(), CAP_STATE_KIND);
            prop_assert_eq!(event.version, CAP_STATE_VERSION);
            prop_assert!(event.cap_granted("time.now"));

            let expect_opt = offer_opt && !deny_opt;
            prop_assert_eq!(event.optional_granted("cache-write"), expect_opt);
            if !expect_opt {
                let expected_reason = if deny_opt {
                    ShortfallReason::DeniedByUser
                } else {
                    ShortfallReason::NotOfferedByHost
                };
                prop_assert_eq!(event.optional_reason("cache-write"), Some(expected_reason));
                prop_assert_eq!(
                    event.optional_degrade_note("cache-write"),
                    Some("Runs without local cache.")
                );
            }

            // Canonical JSON round-trip preserves exact CapStateEvent equality.
            let json = event.to_json().unwrap();
            let decoded = CapStateEvent::from_json(&json).unwrap();
            prop_assert_eq!(decoded, event);
        }
    }

    /// `validate_requirements_doc` rejects AST depths exceeding `MAX_EXPR_DEPTH`
    /// and optional clause counts exceeding `MAX_OPTIONAL_CLAUSES`.
    #[test]
    fn cap_expr_validation_enforces_depth_and_optional_clause_limits(
        extra_depth in 1usize..=4,
        extra_opt in 1usize..=4,
    ) {
        let mut expr = CapExpr::atom("time.now");
        for _ in 0..(MAX_EXPR_DEPTH + extra_depth) {
            expr = CapExpr::AllOf(vec![expr]);
        }
        let deep_doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: expr,
            optional: Vec::new(),
        };
        prop_assert!(validate_requirements_doc(&deep_doc).is_err());

        let optional: Vec<OptionalClause> = (0..(MAX_OPTIONAL_CLAUSES + extra_opt))
            .map(|i| OptionalClause {
                id: format!("opt-{i}"),
                expr: CapExpr::atom("time.now"),
                degrade_note: None,
            })
            .collect();
        let wide_opt_doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::atom("time.now"),
            optional,
        };
        prop_assert!(validate_requirements_doc(&wide_opt_doc).is_err());
    }
}
