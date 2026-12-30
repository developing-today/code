//! Cloud scalability, PostgREST response classification, Owner vs. Grantee
//! error collapse, and keyset pagination boundary tests for `id-pg`
//! (Refs #5805, #13760, #13762, #13763).

use std::error::Error;

use id_pg::{
    Audience, CollectionAllowlist, ColumnDecl, Consistency, ContentRange, Direction, ErrorCode,
    Failure, Feature, ModeChoices, OrderKey, Query, ReadError, ReadMode, Refusal, RefusalCode,
    Translator, classify_response, effective_ordering,
};

type TestResult = Result<(), Box<dyn Error>>;

fn metrics_collection(max_limit: Option<u32>) -> CollectionAllowlist {
    CollectionAllowlist {
        schema: "analytics".to_owned(),
        relation: "service_metrics".to_owned(),
        columns: vec![
            ColumnDecl {
                name: "metric_id".to_owned(),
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
        unique_key: vec!["metric_id".to_owned()],
        max_limit,
    }
}

#[test]
fn classify_response_and_audience_collapse_protect_cloud_gateways() -> TestResult {
    assert!(classify_response(200, true).is_ok());
    assert_eq!(classify_response(200, false), Err(Failure::NonJsonBody));
    assert_eq!(classify_response(429, true), Err(Failure::Status(429)));
    assert_eq!(classify_response(503, true), Err(Failure::Status(503)));

    let rate_err_owner = Failure::Status(429).to_error(Audience::Owner);
    let rate_err_grantee = Failure::Status(429).to_error(Audience::Grantee);
    assert_eq!(rate_err_owner.code, ErrorCode::RateLimited);
    assert_eq!(rate_err_grantee.code, ErrorCode::RateLimited);

    let shape = Refusal::shape(Feature::OffsetUnsupported);
    let encoded = serde_json::to_string(&shape)?;
    let decoded: Refusal = serde_json::from_str(&encoded)?;
    assert_eq!(decoded, shape);
    assert_eq!(decoded.code, RefusalCode::QueryShapeRefused);
    assert_eq!(
        ErrorCode::from(RefusalCode::LimitExceeded),
        ErrorCode::LimitExceeded
    );
    assert_eq!(
        ErrorCode::from(RefusalCode::NotAvailable),
        ErrorCode::NotAvailable
    );

    let type_fail = Failure::TypeMapping {
        column: "latency_ms".to_owned(),
        declared_type: "bigint".to_owned(),
    };
    let owner_type_err = type_fail.to_error(Audience::Owner);
    assert_eq!(owner_type_err.code, ErrorCode::TypeMappingFailed);
    assert!(owner_type_err.body().contains("type_mapping_failed"));
    Ok(())
}

#[test]
fn translator_and_effective_ordering_enforce_bounded_keyset_reads() -> TestResult {
    let col = metrics_collection(Some(100));
    let translator = Translator::try_new(vec![col.clone()])
        .map_err(|msg| format!("valid allowlist failed: {msg}"))?;

    let valid = Query::read("service_metrics")
        .with_order("recorded_at", Direction::Desc)
        .with_limit(100);
    let req = translator.translate(&valid)?;
    assert_eq!(req.method, "GET");
    assert_eq!(req.path, "/service_metrics");
    assert_eq!(req.accept_profile, "analytics");

    let over_cap = Query::read("service_metrics").with_limit(101);
    assert!(translator.translate(&over_cap).is_err());

    let ordered = effective_ordering(
        &col,
        &[OrderKey {
            column: "recorded_at".to_owned(),
            direction: Direction::Desc,
        }],
    );
    assert_eq!(ordered.len(), 2);
    assert_eq!(ordered[0].column, "recorded_at");
    assert_eq!(ordered[1].column, "metric_id");

    let mut modes = ModeChoices::new();
    assert!(matches!(
        modes.mode_for("service_metrics"),
        Err(ReadError::ModeNotChosen)
    ));
    modes.choose("service_metrics", ReadMode::Materialized);
    assert_eq!(
        modes.mode_for("service_metrics").ok(),
        Some(ReadMode::Materialized)
    );
    assert_eq!(Consistency::PerRequest.name(), "per_request");

    let partial = ContentRange::parse("items 0-99/250");
    assert_eq!(
        partial,
        Some(ContentRange::Rows {
            first: 0,
            last: 99,
            total: Some(250),
        })
    );
    if let Some(range) = partial {
        assert_eq!(range.says_complete(), Some(false));
        assert!(range.describes(100));
        assert!(!range.describes(99));
    }
    assert!(ContentRange::parse("50-40/100").is_none());
    Ok(())
}
