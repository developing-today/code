//! Cross-module property-based tests for `cap_class`, `cap_expr`, and `cap_state`.
//!
//! Run telemetry: `Gemini` (runtime exposes only the generic name `Gemini`)
//! | `2026-12-23T23:48:01Z` (`2026-12-23T17:48:01-06:00`).
//!
//! Covers:
//! - `cap_class` total fail-closed resolution (`resolve_cap_class` idempotence, exact lookup for
//!   `CAP_CLASSES`, fail-closed `UNKNOWN_CAP_CLASS` fallback, unique non-disclosing `CLASS_NONE`).
//! - `cap_expr` tree metrics (`depth`, `node_count`, `collect_referenced_caps`) and
//!   `evaluate_requirements` satisfaction/denial gating.
//! - `cap_state::CapStateEvent::from_outcome` bijection with `EvalOutcome::Satisfied`, canonical
//!   JSON round-trip (`to_json` / `from_json`), `cap_granted` / `optional_granted` accuracy, and
//!   strict rejection of tampered `kind` or `version`.

use std::collections::BTreeSet;

use id_caps::cap_class::{
    CAP_CLASSES, CLASS_NONE, CLASS_UNKNOWN, UNKNOWN_CAP_CLASS, cap_class, resolve_cap_class,
};
use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapOfferSet, CapRequirementsDoc, EvalContext, OptionalClause,
    collect_referenced_caps, evaluate_requirements, validate_requirements_doc,
};
use id_caps::cap_state::{CAP_STATE_KIND, CAP_STATE_VERSION, CapStateError, CapStateEvent};
use id_caps::world_caps::{PROVIDER_REGISTRY, default_ceiling_names};
use proptest::prelude::*;

fn arb_default_ceiling_subset() -> impl Strategy<Value = Vec<String>> {
    let names: Vec<String> = default_ceiling_names().into_iter().collect();
    let len = names.len();
    prop::collection::btree_set(0usize..len, 1..=6).prop_map(move |idxs| {
        idxs.into_iter()
            .filter_map(|i| names.get(i).cloned())
            .collect()
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `resolve_cap_class` is idempotent across all known classes and arbitrary
    /// unknown strings, failing closed to `UNKNOWN_CAP_CLASS` with `disclosing() == true`.
    #[test]
    fn cap_class_resolution_idempotence_and_fail_closed(
        idx in 0usize..CAP_CLASSES.len(),
        candidate in "[a-zA-Z0-9_\\.\\-]{0,28}",
    ) {
        let Some(entry) = CAP_CLASSES.get(idx) else {
            prop_assert!(false, "CAP_CLASSES index out of bounds");
            return Ok(());
        };
        prop_assert_eq!(cap_class(entry.id), Some(entry));
        prop_assert_eq!(resolve_cap_class(entry.id), entry);
        prop_assert_eq!(resolve_cap_class(resolve_cap_class(entry.id).id), entry);
        prop_assert_eq!(entry.disclosing(), entry.id != CLASS_NONE);

        let resolved = resolve_cap_class(&candidate);
        prop_assert_eq!(resolve_cap_class(resolved.id), resolved);
        if cap_class(&candidate).is_none() {
            prop_assert_eq!(resolved, &UNKNOWN_CAP_CLASS);
            prop_assert_eq!(resolved.id, CLASS_UNKNOWN);
            prop_assert!(resolved.disclosing());
        }
    }

    /// `evaluate_requirements` and `CapStateEvent::from_outcome` agree on satisfaction,
    /// agreement hash, granted capability membership, optional degradation, and JSON round-trip.
    #[test]
    fn cap_expr_eval_to_cap_state_event_roundtrip(
        req_caps in arb_default_ceiling_subset(),
        deny_first in any::<bool>(),
        offer_optional in any::<bool>(),
    ) {
        let opt_cap = "nonexistent.optional.cap";
        let doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::AllOf(req_caps.iter().map(|c| CapExpr::atom(c.clone())).collect()),
            optional: vec![OptionalClause {
                id: "opt-telemetry".to_owned(),
                expr: CapExpr::atom(if offer_optional {
                    req_caps[0].as_str()
                } else {
                    opt_cap
                }),
                degrade_note: Some("optional feature disabled".to_owned()),
            }],
        };
        prop_assert!(validate_requirements_doc(&doc).is_ok());

        let host_ceiling = CapOfferSet::from_owned_names(req_caps.clone());
        let client_offers = CapOfferSet::from_owned_names(req_caps.clone());
        let mut user_denied = BTreeSet::new();
        if deny_first {
            user_denied.insert(req_caps[0].clone());
        }

        let ctx = EvalContext {
            registry: &PROVIDER_REGISTRY,
            host_ceiling: &host_ceiling,
            client_offers: &client_offers,
            user_denied: &user_denied,
            release_digest: "sha256:run-234801z-test",
        };

        let outcome = evaluate_requirements(&doc, &ctx);
        if deny_first {
            prop_assert!(!outcome.is_satisfied());
            prop_assert!(CapStateEvent::from_outcome(&outcome).is_none());
        } else {
            prop_assert!(outcome.is_satisfied());
            let Some(event) = CapStateEvent::from_outcome(&outcome) else {
                prop_assert!(false, "satisfied outcome must yield CapStateEvent");
                return Ok(());
            };
            prop_assert_eq!(event.kind.as_str(), CAP_STATE_KIND);
            prop_assert_eq!(event.version, CAP_STATE_VERSION);
            prop_assert_eq!(Some(event.agreement_hash.clone()), outcome.agreement_digest_hex());
            for cap in &req_caps {
                prop_assert!(event.cap_granted(cap));
            }
            prop_assert_eq!(event.optional_granted("opt-telemetry"), offer_optional);

            let Ok(json) = event.to_json() else {
                prop_assert!(false, "CapStateEvent::to_json must succeed");
                return Ok(());
            };
            let Ok(decoded) = CapStateEvent::from_json(&json) else {
                prop_assert!(false, "CapStateEvent::from_json must round-trip");
                return Ok(());
            };
            prop_assert_eq!(decoded, event);
        }
    }

    /// `CapStateEvent::from_json` fails closed on any non-matching `kind` or `version`.
    #[test]
    fn cap_state_event_rejects_tampered_kind_and_version(
        bad_kind in "[a-z_]{1,16}",
        bad_version in any::<u32>(),
    ) {
        let req_caps: Vec<String> = default_ceiling_names().into_iter().take(1).collect();
        let doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::atom(req_caps[0].clone()),
            optional: vec![],
        };
        let offer = CapOfferSet::from_owned_names(req_caps);
        let empty = BTreeSet::new();
        let ctx = EvalContext {
            registry: &PROVIDER_REGISTRY,
            host_ceiling: &offer,
            client_offers: &offer,
            user_denied: &empty,
            release_digest: "sha256:tamper-check",
        };
        let outcome = evaluate_requirements(&doc, &ctx);
        let Some(base_event) = CapStateEvent::from_outcome(&outcome) else {
            prop_assert!(false, "baseline satisfied outcome must produce CapStateEvent");
            return Ok(());
        };

        if bad_kind != CAP_STATE_KIND {
            let mut tampered = base_event.clone();
            tampered.kind = bad_kind;
            if let Ok(json) = tampered.to_json() {
                prop_assert!(matches!(
                    CapStateEvent::from_json(&json),
                    Err(CapStateError::WrongKind(_))
                ));
            }
        }

        if bad_version != CAP_STATE_VERSION {
            let mut tampered = base_event;
            tampered.version = bad_version;
            if let Ok(json) = tampered.to_json() {
                prop_assert!(matches!(
                    CapStateEvent::from_json(&json),
                    Err(CapStateError::UnsupportedVersion(_))
                ));
            }
        }
    }

    /// `CapExpr` tree metrics (`depth`, `node_count`) and `collect_referenced_caps`
    /// accurately reflect nested `AllOf`/`AnyOf` structure.
    #[test]
    fn cap_expr_tree_metrics_and_referenced_caps_exact(
        left in arb_default_ceiling_subset(),
        right in arb_default_ceiling_subset(),
    ) {
        let tree = CapExpr::AllOf(vec![
            CapExpr::AllOf(left.iter().map(|c| CapExpr::atom(c.clone())).collect()),
            CapExpr::AnyOf(right.iter().map(|c| CapExpr::atom(c.clone())).collect()),
        ]);
        prop_assert_eq!(tree.depth(), 3);
        prop_assert_eq!(tree.node_count(), 3 + left.len() + right.len());

        let refs = collect_referenced_caps(&tree);
        let expected: BTreeSet<String> = left.into_iter().chain(right).collect();
        prop_assert_eq!(refs, expected);
    }
}

#[test]
fn cap_classes_table_contains_unique_ids_and_class_none() {
    let mut seen = BTreeSet::new();
    for entry in CAP_CLASSES {
        assert!(
            seen.insert(entry.id),
            "duplicate cap class id: {}",
            entry.id
        );
    }
    assert!(seen.contains(CLASS_NONE));
}
