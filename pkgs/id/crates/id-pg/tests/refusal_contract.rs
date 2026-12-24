#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_pg::{Feature, Refusal, RefusalCode};

#[test]
fn refusal_codes_and_features_expose_canonical_names() {
    assert_eq!(RefusalCode::QueryShapeRefused.name(), "query_shape_refused");
    assert_eq!(RefusalCode::LimitExceeded.name(), "limit_exceeded");
    assert_eq!(RefusalCode::NotAvailable.name(), "not_available");

    assert_eq!(Feature::JoinUnsupported.name(), "join_unsupported");
    assert_eq!(Feature::BooleanUnsupported.name(), "boolean_unsupported");
    assert_eq!(
        Feature::TextPatternUnsupported.name(),
        "text_pattern_unsupported"
    );
    assert_eq!(Feature::OffsetUnsupported.name(), "offset_unsupported");
    assert_eq!(Feature::CountUnsupported.name(), "count_unsupported");
    assert_eq!(Feature::RpcUnsupported.name(), "rpc_unsupported");
    assert_eq!(Feature::WriteUnsupported.name(), "write_unsupported");
    assert_eq!(
        Feature::DiscoveryUnsupported.name(),
        "discovery_unsupported"
    );
    assert_eq!(Feature::FieldUnsupported.name(), "field_unsupported");
    assert_eq!(Feature::SqlUnsupported.name(), "sql_unsupported");
    assert_eq!(Feature::LimitExceeded.name(), "limit_exceeded");
}

#[test]
fn refusal_constructors_and_serde_roundtrip() {
    let shape = Refusal::shape(Feature::OffsetUnsupported);
    assert_eq!(shape.code, RefusalCode::QueryShapeRefused);
    assert_eq!(shape.feature, Some(Feature::OffsetUnsupported));

    let limit = Refusal::limit_exceeded();
    assert_eq!(limit.code, RefusalCode::LimitExceeded);
    assert_eq!(limit.feature, Some(Feature::LimitExceeded));

    let unavail = Refusal::not_available();
    assert_eq!(unavail.code, RefusalCode::NotAvailable);
    assert_eq!(unavail.feature, None);

    let rt: Refusal = serde_json::from_str(&serde_json::to_string(&shape).unwrap()).unwrap();
    assert_eq!(rt, shape);
}
