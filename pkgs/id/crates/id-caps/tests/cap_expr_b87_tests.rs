#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapOfferSet, MAX_EXPR_DEPTH, MAX_EXPR_NODES,
    MAX_OPTIONAL_CLAUSES, ParamVal, collect_referenced_caps, parse_requirements_toml,
};

#[test]
fn cap_expr_depth_node_count_and_referenced_caps() {
    assert_eq!(CAP_EXPR_SCHEMA_VERSION, 1);
    assert!(MAX_EXPR_DEPTH >= 4);
    assert!(MAX_EXPR_NODES >= 16);
    assert!(MAX_OPTIONAL_CLAUSES >= 8);

    let mut params = BTreeMap::new();
    params.insert("max_bytes".to_string(), ParamVal::Int(4096));
    params.insert("readonly".to_string(), ParamVal::Bool(true));

    let expr = CapExpr::AllOf(vec![
        CapExpr::atom("chat.say"),
        CapExpr::AnyOf(vec![
            CapExpr::atom_with_params("kv.get", params),
            CapExpr::atom("blob.get"),
        ]),
    ]);

    assert_eq!(expr.depth(), 3);
    assert_eq!(expr.node_count(), 5);

    let refs = collect_referenced_caps(&expr);
    assert_eq!(refs.len(), 3);
    assert!(refs.contains("chat.say"));
    assert!(refs.contains("kv.get"));
    assert!(refs.contains("blob.get"));
}

#[test]
fn cap_offer_set_inserts_and_tracks_params() {
    let mut offers = CapOfferSet::from_names(["chat.say", "kv.get"]);
    offers.insert("blob.get");
    offers.with_param("kv.get", "scope", ParamVal::Str("world".to_string()));

    assert!(offers.contains("chat.say"));
    assert!(offers.contains("blob.get"));
    assert!(!offers.contains("net.http"));
    let kv_params = offers.params_for("kv.get").unwrap();
    assert_eq!(
        kv_params.get("scope"),
        Some(&ParamVal::Str("world".to_string()))
    );
}

#[test]
fn parse_requirements_toml_rejects_malformed_input() {
    assert!(parse_requirements_toml("not valid toml = [").is_err());
    assert!(parse_requirements_toml("").is_err());
}
