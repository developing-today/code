#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapOfferSet, CapRequirementsDoc, ParamVal,
    collect_referenced_caps, validate_requirements_doc,
};

#[test]
fn cap_expr_depth_node_count_and_referenced_caps() {
    let expr = CapExpr::AllOf(vec![
        CapExpr::atom("world.chat"),
        CapExpr::AnyOf(vec![
            CapExpr::atom("device.screen"),
            CapExpr::atom("device.keyboard"),
        ]),
    ]);
    assert_eq!(expr.depth(), 3);
    assert_eq!(expr.node_count(), 5);
    assert_eq!(
        collect_referenced_caps(&expr),
        BTreeSet::from([
            "device.keyboard".to_owned(),
            "device.screen".to_owned(),
            "world.chat".to_owned(),
        ])
    );
}

#[test]
fn validate_requirements_doc_accepts_valid_and_rejects_bad_schema_version() {
    let valid = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::AllOf(vec![CapExpr::atom("world.chat")]),
        optional: Vec::new(),
    };
    assert!(validate_requirements_doc(&valid).is_ok());

    let bad = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION + 1,
        required: CapExpr::AllOf(vec![]),
        optional: Vec::new(),
    };
    assert!(validate_requirements_doc(&bad).is_err());
}

#[test]
fn cap_offer_set_stores_names_and_typed_parameters() {
    let mut offers = CapOfferSet::from_names(["world.chat", "http.fetch"]);
    offers.with_param("http.fetch", "max_bytes", ParamVal::Int(4096));
    assert!(offers.contains("world.chat"));
    assert!(offers.contains("http.fetch"));
    assert!(!offers.contains("exec.python"));

    let params = offers.params_for("http.fetch").expect("params exist");
    assert_eq!(params.get("max_bytes"), Some(&ParamVal::Int(4096)));
}
