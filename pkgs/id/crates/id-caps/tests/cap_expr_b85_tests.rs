#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapExprParseError, CapOfferSet, CapRequirementsDoc,
    OptionalClause, ParamVal, collect_referenced_caps, validate_requirements_doc,
};

#[test]
fn expr_depth_node_count_and_referenced_caps_match_structure() {
    let expr = CapExpr::AllOf(vec![
        CapExpr::atom("records.read"),
        CapExpr::AnyOf(vec![CapExpr::atom("time.now"), CapExpr::atom("chat.read")]),
    ]);
    assert_eq!(expr.depth(), 3);
    assert_eq!(expr.node_count(), 5);
    assert_eq!(
        collect_referenced_caps(&expr),
        BTreeSet::from([
            "chat.read".to_owned(),
            "records.read".to_owned(),
            "time.now".to_owned(),
        ])
    );
}

#[test]
fn validate_requirements_doc_rejects_bad_schema_and_duplicate_optional_ids() {
    let bad_schema = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION + 1,
        required: CapExpr::atom("time.now"),
        optional: Vec::new(),
    };
    assert_eq!(
        validate_requirements_doc(&bad_schema),
        Err(CapExprParseError::UnsupportedSchemaVersion(
            CAP_EXPR_SCHEMA_VERSION + 1
        ))
    );

    let dup_opt = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::atom("time.now"),
        optional: vec![
            OptionalClause {
                id: "opt-a".to_owned(),
                expr: CapExpr::atom("records.read"),
                degrade_note: None,
            },
            OptionalClause {
                id: "opt-a".to_owned(),
                expr: CapExpr::atom("chat.read"),
                degrade_note: None,
            },
        ],
    };
    assert_eq!(
        validate_requirements_doc(&dup_opt),
        Err(CapExprParseError::DuplicateOptionalId("opt-a".to_owned()))
    );
}

#[test]
fn cap_offer_set_inserts_and_stores_parameters() {
    let offers = CapOfferSet::from_names(["records.read"])
        .with_param("records.read", "limit", ParamVal::Int(100));
    assert!(offers.contains("records.read"));
    assert!(!offers.contains("net.out"));
    let params = offers.params_for("records.read").expect("params must exist");
    assert_eq!(params.get("limit"), Some(&ParamVal::Int(100)));
}
