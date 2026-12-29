//! Allowlist validation and query translator refusal contract tests.
#![allow(missing_docs)]

use id_pg::{
    CollectionAllowlist, ColumnDecl, CountPref, DEFAULT_MAX_LIMIT, Direction, Feature, FilterExpr,
    FilterLeaf, FilterOp, Method, OrderKey, Pagination, Query, RefusalCode, SelectItem, Target,
    Translator, Value, effective_ordering,
};

fn items_allowlist(max_limit: Option<u32>) -> CollectionAllowlist {
    CollectionAllowlist {
        schema: "public".to_owned(),
        relation: "items".to_owned(),
        columns: vec![
            ColumnDecl {
                name: "id".to_owned(),
                filterable: true,
                orderable: true,
            },
            ColumnDecl {
                name: "title".to_owned(),
                filterable: true,
                orderable: true,
            },
            ColumnDecl {
                name: "notes".to_owned(),
                filterable: false,
                orderable: false,
            },
        ],
        unique_key: vec!["id".to_owned()],
        max_limit,
    }
}

#[test]
fn allowlist_helpers_and_validation_enforce_identifier_and_key_invariants() {
    let valid = items_allowlist(None);
    assert_eq!(valid.validate(), Ok(()));
    assert_eq!(valid.effective_max_limit(), DEFAULT_MAX_LIMIT);
    assert!(valid.is_declared("id"));
    assert!(valid.is_filterable("title"));
    assert!(!valid.is_filterable("notes"));
    assert!(!valid.is_orderable("notes"));
    assert!(!valid.is_declared("secret_col"));
    assert_eq!(valid.declared_column_names(), vec!["id", "title", "notes"]);

    let custom_cap = items_allowlist(Some(50));
    assert_eq!(custom_cap.effective_max_limit(), 50);

    let mut empty_key = items_allowlist(None);
    empty_key.unique_key.clear();
    assert!(empty_key.validate().is_err());

    let mut bad_key = items_allowlist(None);
    bad_key.unique_key = vec!["undeclared".to_owned()];
    assert!(bad_key.validate().is_err());

    let mut reserved_col = items_allowlist(None);
    reserved_col.columns.push(ColumnDecl {
        name: "select".to_owned(),
        filterable: true,
        orderable: true,
    });
    assert!(reserved_col.validate().is_err());
}

#[test]
fn translator_builds_get_request_and_appends_unique_key_tiebreak()
-> Result<(), Box<dyn std::error::Error>> {
    let allowlist = items_allowlist(Some(25));
    let ordering = effective_ordering(
        &allowlist,
        &[OrderKey {
            column: "title".to_owned(),
            direction: Direction::Desc,
        }],
    );
    assert_eq!(ordering.len(), 2);
    assert_eq!(ordering[0].column, "title");
    assert_eq!(ordering[1].column, "id");

    let translator = Translator::try_new(vec![allowlist])?;
    let mut query = Query::read("items")
        .with_limit(10)
        .with_order("title", Direction::Desc);
    query.select = vec![SelectItem::Column("title".to_owned())];
    query.filter = Some(FilterExpr::And(vec![
        FilterExpr::Leaf(FilterLeaf {
            column: "title".to_owned(),
            op: FilterOp::Eq,
            value: Value::Text("hello".to_owned()),
        }),
        FilterExpr::Leaf(FilterLeaf {
            column: "id".to_owned(),
            op: FilterOp::IsNull,
            value: Value::Bool(true),
        }),
    ]));

    let req = translator.translate(&query)?;
    assert_eq!(req.method, "GET");
    assert_eq!(req.path, "/items");
    assert_eq!(req.accept_profile, "public");
    assert!(req.cursor_only.iter().any(|c| c == "id"));
    Ok(())
}

#[test]
fn translator_refuses_writes_counts_embeds_not_and_over_limit()
-> Result<(), Box<dyn std::error::Error>> {
    let translator = Translator::try_new(vec![items_allowlist(Some(20))])?;

    let mut write_query = Query::read("items");
    write_query.method = Method::Post;
    let write_err = translator.translate(&write_query);
    assert!(
        matches!(write_err, Err(ref r) if r.code == RefusalCode::QueryShapeRefused && r.feature == Some(Feature::WriteUnsupported))
    );

    let mut rpc_query = Query::read("items");
    rpc_query.target = Target::Rpc("do_work".to_owned());
    let rpc_err = translator.translate(&rpc_query);
    assert!(matches!(rpc_err, Err(ref r) if r.feature == Some(Feature::RpcUnsupported)));

    let mut count_query = Query::read("items");
    count_query.count = CountPref::Exact;
    let count_err = translator.translate(&count_query);
    assert!(matches!(count_err, Err(ref r) if r.feature == Some(Feature::CountUnsupported)));

    let mut embed_query = Query::read("items");
    embed_query.select = vec![SelectItem::Embed {
        relation: "other".to_owned(),
        items: vec![SelectItem::Column("id".to_owned())],
    }];
    let embed_err = translator.translate(&embed_query);
    assert!(matches!(embed_err, Err(ref r) if r.feature == Some(Feature::JoinUnsupported)));

    let mut not_query = Query::read("items");
    not_query.filter = Some(FilterExpr::Not(Box::new(FilterExpr::Leaf(FilterLeaf {
        column: "id".to_owned(),
        op: FilterOp::Eq,
        value: Value::Int(1),
    }))));
    let not_err = translator.translate(&not_query);
    assert!(matches!(not_err, Err(ref r) if r.feature == Some(Feature::BooleanUnsupported)));

    let over_limit = Query::read("items").with_limit(21);
    let limit_err = translator.translate(&over_limit);
    assert!(matches!(limit_err, Err(ref r) if r.code == RefusalCode::LimitExceeded));

    let mut bad_pagination = Query::read("items");
    bad_pagination.pagination = Pagination::Keyset { cursor: vec![] };
    assert!(translator.translate(&bad_pagination).is_err());
    Ok(())
}
