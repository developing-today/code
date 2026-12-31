//! Property-based tests for `session_synth::wire_serde` and `world_caps::client`.
//!
//! Run tag: `055832z` (`2026-12-31T05:58:32Z` / `2026-12-30T23:58:32-06:00`).
//! Model: `Gemini` (runtime exposes only the generic name `Gemini`).
//! Refs #4403, Refs #25105.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::cap_expr::{CapExpr, CapRequirementsDoc, OptionalClause, ParamVal};
use id_caps::session_synth::wire_serde::{CapExprToml, CapRequirementsToml};
use id_caps::world_caps::{
    CLIENT_CATALOG_ENTRIES, CLIENT_FILE_READ_MANIFEST, CLIENT_FILE_READ_NAME,
    CLIENT_NOTIFY_MANIFEST, CLIENT_NOTIFY_NAME, CLIENT_PROVIDER_NAMESPACE, CapLedger, Decision,
    DefaultCeiling, MAX_CLIENT_FILE_READ_BYTES, MAX_CLIENT_NOTIFY_RESPONSE_BYTES,
    PROVIDER_REGISTRY, ProviderKind, ProviderSide, RequiredScope, default_ceiling_from,
};
use proptest::prelude::*;

fn arb_param_val() -> impl Strategy<Value = ParamVal> {
    prop_oneof![
        "[a-z0-9_\\-\\.]{1,16}".prop_map(ParamVal::Str),
        (-10_000i64..=10_000i64).prop_map(ParamVal::Int),
        any::<bool>().prop_map(ParamVal::Bool),
        prop::collection::vec("[a-z0-9_\\-]{1,10}", 0..=4).prop_map(ParamVal::StrList),
    ]
}

fn arb_params() -> impl Strategy<Value = BTreeMap<String, ParamVal>> {
    prop::collection::btree_map("[a-z][a-z0-9_]{1,10}", arb_param_val(), 0..=4)
}

fn arb_cap_expr() -> impl Strategy<Value = CapExpr> {
    let leaf = ("[a-z][a-z0-9_\\.]{2,14}", arb_params())
        .prop_map(|(cap, params)| CapExpr::Atom { cap, params });
    leaf.prop_recursive(3, 16, 4, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..=4).prop_map(CapExpr::AllOf),
            prop::collection::vec(inner, 0..=4).prop_map(CapExpr::AnyOf),
        ]
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn wire_serde_cap_expr_and_requirements_lossless_json_roundtrip(
        required in arb_cap_expr(),
        opt_expr in arb_cap_expr(),
        clause_id in "[a-z][a-z0-9_\\-]{1,12}",
        degrade_note in prop::option::of("[a-z ]{1,24}"),
    ) {
        let expr_wire = CapExprToml::from_cap_expr(&required);
        prop_assert_eq!(expr_wire.to_cap_expr().ok(), Some(required.clone()));

        let expr_json = serde_json::to_string(&expr_wire)
            .map_err(|err| TestCaseError::fail(format!("expr json encode failed: {err}")))?;
        let expr_wire2: CapExprToml = serde_json::from_str(&expr_json)
            .map_err(|err| TestCaseError::fail(format!("expr json decode failed: {err}")))?;
        prop_assert_eq!(expr_wire2.to_cap_expr().ok(), Some(required.clone()));

        let doc = CapRequirementsDoc {
            schema_version: 1,
            required,
            optional: vec![OptionalClause {
                id: clause_id,
                expr: opt_expr,
                degrade_note,
            }],
        };
        let doc_wire = CapRequirementsToml::from_requirements_doc(&doc);
        let doc_json = serde_json::to_string(&doc_wire)
            .map_err(|err| TestCaseError::fail(format!("doc json encode failed: {err}")))?;
        let doc_wire2: CapRequirementsToml = serde_json::from_str(&doc_json)
            .map_err(|err| TestCaseError::fail(format!("doc json decode failed: {err}")))?;
        prop_assert_eq!(doc_wire2.to_requirements_doc().ok(), Some(doc));
    }

    #[test]
    fn world_caps_client_catalog_invariants_and_default_exclusion(
        idx in 0usize..CLIENT_CATALOG_ENTRIES.len(),
    ) {
        let entry = &CLIENT_CATALOG_ENTRIES[idx];
        prop_assert!(entry.name.starts_with(CLIENT_PROVIDER_NAMESPACE));
        prop_assert_eq!(entry.side, ProviderSide::Client);
        prop_assert_eq!(entry.default_ceiling, DefaultCeiling::Excluded);
        prop_assert_eq!(entry.required_scope, RequiredScope::Join);
        prop_assert_eq!(entry.kind, ProviderKind::Request);
        prop_assert_eq!(entry.side_contract_violation(), None);

        let looked_up = PROVIDER_REGISTRY.get(entry.name);
        prop_assert!(looked_up.is_some());
        if let Some(found) = looked_up {
            prop_assert_eq!(found.name, entry.name);
            prop_assert_eq!(found.side, ProviderSide::Client);
            prop_assert_eq!(found.default_ceiling, DefaultCeiling::Excluded);
        }

        prop_assert!(default_ceiling_from(CLIENT_CATALOG_ENTRIES).is_empty());
        prop_assert!(!PROVIDER_REGISTRY.default_ceiling_names().contains(entry.name));
        prop_assert_eq!(CLIENT_FILE_READ_MANIFEST.name, CLIENT_FILE_READ_NAME);
        prop_assert_eq!(CLIENT_NOTIFY_MANIFEST.name, CLIENT_NOTIFY_NAME);
        prop_assert!(MAX_CLIENT_FILE_READ_BYTES > 0);
        prop_assert!(MAX_CLIENT_NOTIFY_RESPONSE_BYTES > 0);
    }

    #[test]
    fn world_caps_client_providers_require_explicit_ceiling_and_actor_consent(
        idx in 0usize..CLIENT_CATALOG_ENTRIES.len(),
        pre_grant in any::<bool>(),
        grant_on_use in any::<bool>(),
        actor_permits in any::<bool>(),
    ) {
        let cap_name = CLIENT_CATALOG_ENTRIES[idx].name;
        let mut granted = BTreeSet::new();
        if pre_grant {
            granted.insert(cap_name.to_owned());
        }

        let mut ledger = CapLedger::new(granted, grant_on_use);
        // Under default ceiling, client providers are always denied.
        prop_assert!(matches!(ledger.decide_for(cap_name, actor_permits), Decision::Deny(_)));

        // Adding the client provider to the allowed ceiling still enforces actor consent.
        let mut allowed = PROVIDER_REGISTRY.default_ceiling_names();
        allowed.insert(cap_name.to_owned());
        ledger.set_allowed(allowed);
        let decision = ledger.decide_for(cap_name, actor_permits);
        if !actor_permits {
            prop_assert!(matches!(decision, Decision::Deny(_)));
        } else if pre_grant {
            prop_assert!(matches!(decision, Decision::Allow));
        } else if grant_on_use {
            prop_assert!(matches!(decision, Decision::AllowAndGrant));
        } else {
            prop_assert!(matches!(decision, Decision::Deny(_)));
        }
    }
}
