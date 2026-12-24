//! Cross-module property-based tests for `cap_baseline`, `cap_class`,
//! and `cap_expr` (`20261224-155528z`, Refs #4403, Refs #25105).

use std::collections::BTreeSet;

use id_caps::cap_baseline::{
    BaselineHistoryKind, BaselineStore, CapBaseline, ConnectVerdict, evaluate_connect,
};
use id_caps::cap_class::{
    CAP_CLASS_TABLE_VERSION, CAP_CLASSES, CLASS_CHAT_READ, CLASS_NET_OUT, CLASS_NONE,
    CLASS_UNKNOWN, UNKNOWN_CAP_CLASS, cap_class, resolve_cap_class,
};
use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapOfferSet, CapRequirementsDoc, EvalContext, EvalOutcome,
    OptionalClause, collect_referenced_caps, evaluate_requirements, parse_requirements_toml,
    validate_requirements_doc,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, default_ceiling_names};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_cap_class_resolution_idempotence_and_fail_closed_unknown(
        idx in 0usize..CAP_CLASSES.len(),
        unknown_suffix in "[a-z0-9_]{1,10}",
    ) {
        let entry = &CAP_CLASSES[idx];
        prop_assert_eq!(cap_class(entry.id), Some(entry));
        prop_assert_eq!(resolve_cap_class(entry.id), entry);
        prop_assert_eq!(resolve_cap_class(resolve_cap_class(entry.id).id), entry);

        if entry.id == CLASS_NONE {
            prop_assert!(!entry.disclosing());
            prop_assert!(entry.message.is_none());
        } else {
            prop_assert!(entry.disclosing());
            prop_assert!(entry.message.is_some());
        }

        let unknown_id = format!("nonexistent.class.{unknown_suffix}");
        prop_assert!(cap_class(&unknown_id).is_none());
        let resolved = resolve_cap_class(&unknown_id);
        prop_assert_eq!(resolved, &UNKNOWN_CAP_CLASS);
        prop_assert_eq!(resolved.id, CLASS_UNKNOWN);
        prop_assert!(resolved.disclosing());
    }

    #[test]
    fn prop_cap_baseline_narrow_hold_and_store_revoke_invariants(
        world_num in 1u32..=1_000u32,
        rel_num in 1u32..=100u32,
    ) {
        let world = format!("world-{world_num}");
        let rel1 = format!("rel-{rel_num}");
        let rel2 = format!("rel-{}", rel_num + 1);
        let rel3 = format!("rel-{}", rel_num + 2);

        let wide_owned = BTreeSet::from([CLASS_CHAT_READ.to_owned(), CLASS_NET_OUT.to_owned()]);
        let wide_refs = BTreeSet::from([CLASS_CHAT_READ, CLASS_NET_OUT]);
        let narrow_owned = BTreeSet::from([CLASS_CHAT_READ.to_owned()]);
        let narrow_refs = BTreeSet::from([CLASS_CHAT_READ]);

        prop_assert!(matches!(
            evaluate_connect(None, &rel1, Some(&wide_refs)),
            ConnectVerdict::FirstConnect { .. }
        ), "expected FirstConnect");

        let mut bl = CapBaseline::establish(
            &world,
            &rel1,
            wide_owned,
            CAP_CLASS_TABLE_VERSION,
            BaselineHistoryKind::Accept,
            "2026-12-24T00:00:00Z",
        );
        prop_assert!(bl.key_is_current());
        prop_assert_eq!(
            evaluate_connect(Some(&bl), &rel1, Some(&wide_refs)),
            ConnectVerdict::SameReleaseAndTable
        );
        prop_assert!(matches!(
            evaluate_connect(Some(&bl), &rel2, Some(&narrow_refs)),
            ConnectVerdict::Proceed { narrowed: true, .. }
        ), "expected Proceed");

        prop_assert!(bl.narrow(
            &rel2,
            narrow_owned,
            CAP_CLASS_TABLE_VERSION,
            "2026-12-24T01:00:00Z",
        ));
        prop_assert!(!bl.message_set().contains(CLASS_NET_OUT));
        prop_assert!(matches!(
            evaluate_connect(Some(&bl), &rel3, Some(&wide_refs)),
            ConnectVerdict::Hold(_)
        ));

        // Revoking removes class idempotently and triggers diff on store evaluation.
        prop_assert!(bl.revoke_class(CLASS_CHAT_READ, "2026-12-24T02:00:00Z"));
        prop_assert!(!bl.revoke_class(CLASS_CHAT_READ, "2026-12-24T03:00:00Z"));

        let mut store = BaselineStore::new();
        store.insert(bl);
        prop_assert!(store.get(&world).is_some());
        if let Some(diff) = store.evaluate(&world, &narrow_refs) {
            prop_assert!(diff.triggers());
        } else {
            prop_assert!(false, "inserted baseline must evaluate");
        }
    }

    #[test]
    fn prop_cap_expr_evaluation_and_user_denial_precedence(
        opt_id in "[a-z][a-z0-9_-]{1,12}",
        bad_schema in 2u32..=500u32,
    ) {
        let caps: Vec<String> = default_ceiling_names().into_iter().collect();
        prop_assert!(!caps.is_empty());
        let cap = caps[0].clone();

        let doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::atom(cap.clone()),
            optional: vec![OptionalClause {
                id: opt_id,
                expr: CapExpr::atom("nonexistent.optional.cap"),
                degrade_note: Some("optional degraded".to_owned()),
            }],
        };
        prop_assert!(validate_requirements_doc(&doc).is_ok());

        let referenced = collect_referenced_caps(&doc.required);
        prop_assert!(referenced.contains(cap.as_str()));
        prop_assert_eq!(doc.required.node_count(), 1);
        prop_assert_eq!(doc.required.depth(), 1);

        let host_ceiling = CapOfferSet::from_owned_names([cap.clone()]);
        let client_offers = CapOfferSet::from_owned_names([cap.clone()]);
        let empty_denied = BTreeSet::new();
        let ctx = EvalContext {
            registry: &PROVIDER_REGISTRY,
            host_ceiling: &host_ceiling,
            client_offers: &client_offers,
            user_denied: &empty_denied,
            release_digest: "sha256:prop-release",
        };
        let satisfied = evaluate_requirements(&doc, &ctx);
        prop_assert!(satisfied.is_satisfied());
        prop_assert!(satisfied.is_degraded());
        prop_assert!(satisfied.agreement_digest_hex().is_some());

        // User denial overrides host/client offer.
        let denied_set = BTreeSet::from([cap]);
        let denied_ctx = EvalContext {
            user_denied: &denied_set,
            ..ctx
        };
        prop_assert!(matches!(
            evaluate_requirements(&doc, &denied_ctx),
            EvalOutcome::Unsatisfied { .. }
        ), "expected Unsatisfied");

        // Unsupported schema versions fail closed on TOML parse.
        let bad_toml = format!("schema_version = {bad_schema}\n[required]\ncap = \"time.now\"\n");
        prop_assert!(parse_requirements_toml(&bad_toml).is_err());
    }
}
