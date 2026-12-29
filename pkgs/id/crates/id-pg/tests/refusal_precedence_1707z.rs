//! Refusal precedence ladder, allowlist validation, and grantee error collapse
//! contract tests for `id-pg` (design #5805; Refs #5805, Refs #13760, Refs #13762).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_pg::{
    Audience, CollectionAllowlist, ColumnDecl, CountPref, DEFAULT_MAX_LIMIT, Direction, ErrorCode,
    Failure, Feature, FilterExpr, FilterLeaf, FilterOp, Method, OrderKey, Pagination, Query,
    Refusal, RefusalCode, SelectItem, Target, Translator, Value, classify_response,
};

fn items_collection() -> CollectionAllowlist {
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
                name: "created_at".to_owned(),
                filterable: true,
                orderable: true,
            },
            ColumnDecl {
                name: "note".to_owned(),
                filterable: false,
                orderable: false,
            },
        ],
        unique_key: vec!["id".to_owned()],
        max_limit: Some(50),
    }
}

#[test]
fn refusal_precedence_ladder_is_deterministic_under_multi_violation_queries() {
    let translator = Translator::try_new(vec![items_collection()]).unwrap();

    // 1. Non-GET beats non-collection target, count, offset, boolean, embed, unknown relation, limit.
    let mut q = Query {
        method: Method::Delete,
        target: Target::Sql,
        select: vec![SelectItem::Embed {
            relation: "users".to_owned(),
            items: vec![SelectItem::All],
        }],
        filter: Some(FilterExpr::Or(vec![])),
        order: vec![OrderKey {
            column: "note".to_owned(),
            direction: Direction::Asc,
        }],
        pagination: Pagination::Offset { offset: 10 },
        limit: Some(999),
        count: CountPref::Exact,
    };
    assert_eq!(
        translator.translate(&q),
        Err(Refusal::shape(Feature::WriteUnsupported))
    );

    // 2. Non-collection target beats count, offset, boolean, embed.
    q.method = Method::Get;
    assert_eq!(
        translator.translate(&q),
        Err(Refusal::shape(Feature::SqlUnsupported))
    );
    q.target = Target::Rpc("fn_secret".to_owned());
    assert_eq!(
        translator.translate(&q),
        Err(Refusal::shape(Feature::RpcUnsupported))
    );
    q.target = Target::Root;
    assert_eq!(
        translator.translate(&q),
        Err(Refusal::shape(Feature::DiscoveryUnsupported))
    );

    // 3. Count preference beats offset, boolean, embed, unknown relation.
    q.target = Target::Collection("unknown_table".to_owned());
    assert_eq!(
        translator.translate(&q),
        Err(Refusal::shape(Feature::CountUnsupported))
    );

    // 4. Offset / page pagination beats boolean, embed, unknown relation.
    q.count = CountPref::None;
    assert_eq!(
        translator.translate(&q),
        Err(Refusal::shape(Feature::OffsetUnsupported))
    );
    q.pagination = Pagination::Page { page: 2 };
    assert_eq!(
        translator.translate(&q),
        Err(Refusal::shape(Feature::OffsetUnsupported))
    );

    // 5. Non-conjunctive boolean beats embed and unknown relation.
    q.pagination = Pagination::None;
    assert_eq!(
        translator.translate(&q),
        Err(Refusal::shape(Feature::BooleanUnsupported))
    );

    // 6. Embed beats unknown relation.
    q.filter = None;
    assert_eq!(
        translator.translate(&q),
        Err(Refusal::shape(Feature::JoinUnsupported))
    );

    // 7. Unknown relation collapses to not_available before field checks.
    q.select = vec![SelectItem::Column("id".to_owned())];
    assert_eq!(translator.translate(&q), Err(Refusal::not_available()));

    // 8. Non-orderable column refused as field_unsupported before limit_exceeded.
    q.target = Target::Collection("items".to_owned());
    assert_eq!(
        translator.translate(&q),
        Err(Refusal::shape(Feature::FieldUnsupported))
    );

    // 12. Once ordering is valid, limit above cap is refused (never clamped).
    q.order = vec![OrderKey {
        column: "created_at".to_owned(),
        direction: Direction::Desc,
    }];
    assert_eq!(translator.translate(&q), Err(Refusal::limit_exceeded()));

    // Valid query succeeds and emits GET with Accept-Profile pinned to public.
    q.limit = Some(25);
    let req = translator.translate(&q).unwrap();
    assert_eq!(req.method, "GET");
    assert_eq!(req.path, "/items");
    assert_eq!(req.accept_profile, "public");
    assert_eq!(req.cursor_only, vec!["created_at".to_owned()]);
}

#[test]
fn malformed_filter_values_and_keyset_cursor_arity_mismatch_refuse_as_field_unsupported() {
    let translator = Translator::try_new(vec![items_collection()]).unwrap();

    // Comparison against Value::Null is refused (null checks must use FilterOp::IsNull).
    let mut null_cmp = Query::read("items");
    null_cmp.filter = Some(FilterExpr::Leaf(FilterLeaf {
        column: "id".to_owned(),
        op: FilterOp::Eq,
        value: Value::Null,
    }));
    assert_eq!(
        translator.translate(&null_cmp),
        Err(Refusal::shape(Feature::FieldUnsupported))
    );

    // Empty `in` list is refused.
    let mut empty_in = Query::read("items");
    empty_in.filter = Some(FilterExpr::Leaf(FilterLeaf {
        column: "id".to_owned(),
        op: FilterOp::In,
        value: Value::List(Vec::new()),
    }));
    assert_eq!(
        translator.translate(&empty_in),
        Err(Refusal::shape(Feature::FieldUnsupported))
    );

    // Non-finite float is refused.
    let mut nan_cmp = Query::read("items");
    nan_cmp.filter = Some(FilterExpr::Leaf(FilterLeaf {
        column: "id".to_owned(),
        op: FilterOp::Gt,
        value: Value::Float(f64::NAN),
    }));
    assert_eq!(
        translator.translate(&nan_cmp),
        Err(Refusal::shape(Feature::FieldUnsupported))
    );

    // Text-pattern operator on a filterable column is refused as text_pattern_unsupported.
    let mut like_q = Query::read("items");
    like_q.filter = Some(FilterExpr::Leaf(FilterLeaf {
        column: "id".to_owned(),
        op: FilterOp::ILike,
        value: Value::Text("%abc%".to_owned()),
    }));
    assert_eq!(
        translator.translate(&like_q),
        Err(Refusal::shape(Feature::TextPatternUnsupported))
    );

    // Keyset cursor arity mismatch (effective ordering is [created_at, id] => arity 2).
    let mut bad_cursor = Query::read("items").with_order("created_at", Direction::Asc);
    bad_cursor.pagination = Pagination::Keyset {
        cursor: vec![Value::Int(1)],
    };
    assert_eq!(
        translator.translate(&bad_cursor),
        Err(Refusal::shape(Feature::FieldUnsupported))
    );
}

#[test]
fn grantee_error_collapse_makes_4xx_and_unlisted_relation_byte_identical() {
    assert_eq!(classify_response(200, true), Ok(()));
    assert_eq!(classify_response(200, false), Err(Failure::NonJsonBody));
    assert_eq!(classify_response(403, true), Err(Failure::Status(403)));
    assert_eq!(classify_response(429, true), Err(Failure::Status(429)));

    let pre_network = Failure::Refused(Refusal::not_available()).to_error(Audience::Grantee);
    assert_eq!(pre_network.code(), ErrorCode::NotAvailable);
    assert!(!pre_network.has_detail());
    assert_eq!(pre_network.body(), r#"{"code":"not_available"}"#);

    // 401, 403, 404, and 400 all collapse to the exact same grantee body.
    for status in [400_u16, 401, 403, 404, 422] {
        let f = Failure::Status(status);
        assert!(f.collapses_for_grantee());
        let grantee_err = f.to_error(Audience::Grantee);
        assert_eq!(grantee_err.code(), ErrorCode::NotAvailable);
        assert!(!grantee_err.has_detail());
        assert_eq!(grantee_err.body(), pre_network.body());
    }

    // Owner sees credential_unavailable with detail on 401/403.
    let owner_403 = Failure::Status(403).to_error(Audience::Owner);
    assert_eq!(owner_403.code(), ErrorCode::CredentialUnavailable);
    assert!(owner_403.has_detail());
    assert!(owner_403.body().contains("403"));

    // Load/network failures stay visible and retryable for both audiences.
    for (failure, expected_code) in [
        (Failure::Status(429), ErrorCode::RateLimited),
        (Failure::CapacityLimit, ErrorCode::RateLimited),
        (Failure::Deadline, ErrorCode::Timeout),
        (Failure::Connection, ErrorCode::AdapterUnavailable),
        (Failure::Status(503), ErrorCode::AdapterUnavailable),
    ] {
        assert!(failure.is_network_or_load());
        assert!(expected_code.is_retryable());
        assert!(!expected_code.is_client_error());
        assert_eq!(failure.to_error(Audience::Grantee).code(), expected_code);
        assert_eq!(failure.to_error(Audience::Owner).code(), expected_code);
    }

    // Default cap sanity check.
    let mut default_col = items_collection();
    default_col.max_limit = None;
    assert_eq!(default_col.effective_max_limit(), DEFAULT_MAX_LIMIT);
    assert_eq!(RefusalCode::NotAvailable.name(), "not_available");
}
