//! Cloud scale query translation, deterministic refusal precedence,
//! text-pattern/malformed-value guards, and effective ordering tiebreak
//! tests for `id-pg` (Refs #5805, Refs #13760, Refs #5855, Refs #5781).

use std::error::Error;

use id_pg::{
    CollectionAllowlist, ColumnDecl, CountPref, Direction, Feature, FilterExpr, FilterLeaf,
    FilterOp, Method, OrderKey, Pagination, Query, Refusal, RefusalCode, Target, Translator,
    Value, effective_ordering,
};

fn telemetry_collection(max_limit: Option<u32>) -> CollectionAllowlist {
    CollectionAllowlist {
        schema: "public".to_owned(),
        relation: "telemetry".to_owned(),
        columns: vec![
            ColumnDecl {
                name: "id".to_owned(),
                filterable: true,
                orderable: true,
            },
            ColumnDecl {
                name: "recorded_at".to_owned(),
                filterable: true,
                orderable: true,
            },
            ColumnDecl {
                name: "raw_blob".to_owned(),
                filterable: false,
                orderable: false,
            },
        ],
        unique_key: vec!["id".to_owned()],
        max_limit,
    }
}

#[test]
fn refusal_precedence_and_collapsed_not_available_bodies_are_byte_identical()
-> Result<(), Box<dyn Error>> {
    let translator = Translator::try_new(vec![telemetry_collection(Some(100))])
        .map_err(|msg| format!("allowlist setup failed: {msg}"))?;

    // Unlisted relations collapse to byte-identical not_available refusals.
    let err_a = translator.translate(&Query::read("unknown_table_a"));
    let err_b = translator.translate(&Query::read("withheld_table_b"));
    assert_eq!(err_a, Err(Refusal::not_available()));
    assert_eq!(err_b, Err(Refusal::not_available()));
    if let (Err(ra), Err(rb)) = (err_a, err_b) {
        assert!(ra.is_collapsed());
        assert_eq!(ra.body(), rb.body());
    }

    // Precedence: WriteUnsupported beats RpcUnsupported and NotAvailable.
    let mut write_rpc = Query::read("unknown_table");
    write_rpc.method = Method::Post;
    write_rpc.target = Target::Rpc("exec_fn".to_owned());
    assert_eq!(
        translator.translate(&write_rpc),
        Err(Refusal::shape(Feature::WriteUnsupported))
    );

    // Precedence: CountUnsupported beats OffsetUnsupported and BooleanUnsupported.
    let mut count_offset = Query::read("telemetry");
    count_offset.count = CountPref::Exact;
    count_offset.pagination = Pagination::Offset { offset: 25 };
    count_offset.filter = Some(FilterExpr::Or(vec![]));
    assert_eq!(
        translator.translate(&count_offset),
        Err(Refusal::shape(Feature::CountUnsupported))
    );

    // Precedence: OffsetUnsupported beats BooleanUnsupported.
    let mut offset_or = Query::read("telemetry");
    offset_or.pagination = Pagination::Offset { offset: 5 };
    offset_or.filter = Some(FilterExpr::Or(vec![]));
    assert_eq!(
        translator.translate(&offset_or),
        Err(Refusal::shape(Feature::OffsetUnsupported))
    );
    Ok(())
}

#[test]
fn text_pattern_and_malformed_value_filters_refuse_before_network() -> Result<(), Box<dyn Error>> {
    let translator = Translator::try_new(vec![telemetry_collection(Some(50))])
        .map_err(|msg| format!("allowlist setup failed: {msg}"))?;

    for op in [FilterOp::Like, FilterOp::ILike, FilterOp::Fts] {
        assert!(!op.is_supported());
        let mut q = Query::read("telemetry");
        q.filter = Some(FilterExpr::Leaf(FilterLeaf {
            column: "id".to_owned(),
            op,
            value: Value::Text("%abc%".to_owned()),
        }));
        assert_eq!(
            translator.translate(&q),
            Err(Refusal::shape(Feature::TextPatternUnsupported))
        );
    }

    // Non-finite float and empty IN list refuse as FieldUnsupported.
    let mut nan_q = Query::read("telemetry");
    nan_q.filter = Some(FilterExpr::Leaf(FilterLeaf {
        column: "id".to_owned(),
        op: FilterOp::Eq,
        value: Value::Float(f64::NAN),
    }));
    assert_eq!(
        translator.translate(&nan_q),
        Err(Refusal::shape(Feature::FieldUnsupported))
    );

    let mut empty_in = Query::read("telemetry");
    empty_in.filter = Some(FilterExpr::Leaf(FilterLeaf {
        column: "id".to_owned(),
        op: FilterOp::In,
        value: Value::List(vec![]),
    }));
    assert_eq!(
        translator.translate(&empty_in),
        Err(Refusal::shape(Feature::FieldUnsupported))
    );

    // Non-filterable column refuses as FieldUnsupported.
    let mut unfilterable = Query::read("telemetry");
    unfilterable.filter = Some(FilterExpr::Leaf(FilterLeaf {
        column: "raw_blob".to_owned(),
        op: FilterOp::Eq,
        value: Value::Text("x".to_owned()),
    }));
    assert_eq!(
        translator.translate(&unfilterable),
        Err(Refusal::shape(Feature::FieldUnsupported))
    );
    Ok(())
}

#[test]
fn effective_ordering_tiebreak_and_limit_cap_enforcement() -> Result<(), Box<dyn Error>> {
    let col = telemetry_collection(Some(25));
    let translator = Translator::try_new(vec![col.clone()])
        .map_err(|msg| format!("allowlist setup failed: {msg}"))?;

    // Nested And conjunctions are flattened cleanly and within cap translates to GET.
    let mut valid = Query::read("telemetry")
        .with_order("recorded_at", Direction::Desc)
        .with_limit(25);
    valid.filter = Some(FilterExpr::And(vec![
        FilterExpr::Leaf(FilterLeaf {
            column: "id".to_owned(),
            op: FilterOp::Gte,
            value: Value::Int(10),
        }),
        FilterExpr::And(vec![FilterExpr::Leaf(FilterLeaf {
            column: "recorded_at".to_owned(),
            op: FilterOp::Lt,
            value: Value::Int(9_999),
        })]),
    ]));
    if let Some(expr) = &valid.filter {
        assert_eq!(expr.leaf_count(), 2);
        assert!(!expr.contains_unsupported_boolean());
    }
    let req = translator.translate(&valid)?;
    assert_eq!(req.method, "GET");
    assert_eq!(req.path, "/telemetry");

    // Exceeding max_limit refuses with LimitExceeded rather than silently clamping.
    let over = Query::read("telemetry").with_limit(26);
    assert_eq!(translator.translate(&over), Err(Refusal::limit_exceeded()));
    assert_eq!(RefusalCode::LimitExceeded.name(), "limit_exceeded");

    // Effective ordering appends missing unique_key without duplicating if already present.
    let appended = effective_ordering(
        &col,
        &[OrderKey {
            column: "recorded_at".to_owned(),
            direction: Direction::Desc,
        }],
    );
    assert_eq!(appended.len(), 2);
    assert_eq!(appended[1].column, "id");

    let already_has_pk = effective_ordering(
        &col,
        &[OrderKey {
            column: "id".to_owned(),
            direction: Direction::Asc,
        }],
    );
    assert_eq!(already_has_pk.len(), 1);
    Ok(())
}
