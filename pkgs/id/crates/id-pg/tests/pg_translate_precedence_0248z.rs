//! Integration tests for `id_pg::Translator` covering the deterministic
//! refusal precedence ladder, `effective_ordering` unique-key tie-breaking,
//! and keyset cursor translation.
//!
//! Refs #13760.

use id_pg::{
    CollectionAllowlist, ColumnDecl, CountPref, Direction, Feature, FilterExpr, FilterLeaf,
    FilterOp, Method, OrderKey, Pagination, Query, Refusal, SelectItem, Target, Translator, Value,
    effective_ordering,
};

fn items_collection() -> CollectionAllowlist {
    CollectionAllowlist {
        schema: "api".to_owned(),
        relation: "items".to_owned(),
        columns: vec![
            ColumnDecl {
                name: "id".to_owned(),
                filterable: true,
                orderable: true,
            },
            ColumnDecl {
                name: "score".to_owned(),
                filterable: true,
                orderable: true,
            },
            ColumnDecl {
                name: "label".to_owned(),
                filterable: false,
                orderable: false,
            },
        ],
        unique_key: vec!["id".to_owned()],
        max_limit: Some(25),
    }
}

#[test]
fn refusal_precedence_ladder_is_deterministic() -> Result<(), Box<dyn std::error::Error>> {
    let translator = Translator::try_new(vec![items_collection()])?;

    // Build a maximally invalid query and peel off violations in strict precedence order:
    // 1. Non-GET -> write_unsupported
    let mut q = Query {
        method: Method::Delete,
        target: Target::Rpc("do_thing".to_owned()),
        select: vec![SelectItem::Embed {
            relation: "other".to_owned(),
            items: vec![SelectItem::All],
        }],
        filter: Some(FilterExpr::Or(vec![FilterExpr::Leaf(FilterLeaf {
            column: "score".to_owned(),
            op: FilterOp::Like,
            value: Value::Text("%a%".to_owned()),
        })])),
        order: Vec::new(),
        pagination: Pagination::Offset { offset: 10 },
        limit: Some(100),
        count: CountPref::Exact,
    };
    assert_eq!(
        translator.translate(&q),
        Err(Refusal::shape(Feature::WriteUnsupported))
    );

    // 2. Non-collection target -> rpc_unsupported / discovery_unsupported / sql_unsupported
    q.method = Method::Get;
    assert_eq!(
        translator.translate(&q),
        Err(Refusal::shape(Feature::RpcUnsupported))
    );
    q.target = Target::Root;
    assert_eq!(
        translator.translate(&q),
        Err(Refusal::shape(Feature::DiscoveryUnsupported))
    );
    q.target = Target::Sql;
    assert_eq!(
        translator.translate(&q),
        Err(Refusal::shape(Feature::SqlUnsupported))
    );

    // 3. Count preference -> count_unsupported
    q.target = Target::Collection("unlisted".to_owned());
    assert_eq!(
        translator.translate(&q),
        Err(Refusal::shape(Feature::CountUnsupported))
    );

    // 4. Offset pagination -> offset_unsupported
    q.count = CountPref::None;
    assert_eq!(
        translator.translate(&q),
        Err(Refusal::shape(Feature::OffsetUnsupported))
    );

    // 5. Non-conjunctive filter -> boolean_unsupported
    q.pagination = Pagination::None;
    assert_eq!(
        translator.translate(&q),
        Err(Refusal::shape(Feature::BooleanUnsupported))
    );

    // 6. Embed projection -> join_unsupported
    q.filter = Some(FilterExpr::Leaf(FilterLeaf {
        column: "score".to_owned(),
        op: FilterOp::Like,
        value: Value::Text("%a%".to_owned()),
    }));
    assert_eq!(
        translator.translate(&q),
        Err(Refusal::shape(Feature::JoinUnsupported))
    );

    // 7. Unlisted collection -> collapsed not_available
    q.select = vec![SelectItem::All];
    assert_eq!(translator.translate(&q), Err(Refusal::not_available()));

    // 8. Undeclared/non-filterable column -> field_unsupported
    q.target = Target::Collection("items".to_owned());
    q.filter = Some(FilterExpr::Leaf(FilterLeaf {
        column: "label".to_owned(),
        op: FilterOp::Like,
        value: Value::Text("%a%".to_owned()),
    }));
    assert_eq!(
        translator.translate(&q),
        Err(Refusal::shape(Feature::FieldUnsupported))
    );

    // 9. Text-pattern operator on filterable column -> text_pattern_unsupported
    q.filter = Some(FilterExpr::Leaf(FilterLeaf {
        column: "score".to_owned(),
        op: FilterOp::Like,
        value: Value::Text("%a%".to_owned()),
    }));
    assert_eq!(
        translator.translate(&q),
        Err(Refusal::shape(Feature::TextPatternUnsupported))
    );

    // 12. Limit above collection cap (25) -> limit_exceeded
    q.filter = None;
    assert_eq!(translator.translate(&q), Err(Refusal::limit_exceeded()));
    Ok(())
}

#[test]
fn effective_ordering_appends_unique_key_and_keyset_translation_emits_get()
-> Result<(), Box<dyn std::error::Error>> {
    let col = items_collection();
    let requested = vec![OrderKey {
        column: "score".to_owned(),
        direction: Direction::Desc,
    }];
    let eff = effective_ordering(&col, &requested);
    assert_eq!(eff.len(), 2);
    assert_eq!(eff[0].column, "score");
    assert_eq!(eff[1].column, "id");

    let translator = Translator::try_new(vec![col])?;
    let mut query = Query::read("items");
    query.select = vec![SelectItem::Column("score".to_owned())];
    query.order = requested;
    query.pagination = Pagination::Keyset {
        cursor: vec![Value::Int(42), Value::Int(7)],
    };
    query.limit = Some(10);

    let req = translator.translate(&query)?;
    assert_eq!(req.method, "GET");
    assert_eq!(req.path, "/items");
    assert_eq!(req.accept_profile, "api");
    // `id` was not requested in select but is needed for keyset cursor continuation.
    assert_eq!(req.cursor_only, vec!["id".to_owned()]);

    // Wrong cursor arity fails closed as field_unsupported.
    let mut bad_cursor = query;
    bad_cursor.pagination = Pagination::Keyset {
        cursor: vec![Value::Int(42)],
    };
    assert_eq!(
        translator.translate(&bad_cursor),
        Err(Refusal::shape(Feature::FieldUnsupported))
    );
    Ok(())
}
