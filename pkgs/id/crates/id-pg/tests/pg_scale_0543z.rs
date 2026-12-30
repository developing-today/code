//! Integration tests for id-pg refusal wire codes, collapse rules, and caps (Refs #5805, #13760).

use id_pg::{DEFAULT_MAX_LIMIT, Feature, Refusal, RefusalCode};

#[test]
fn refusal_codes_and_feature_wire_names_are_stable() {
    assert!(DEFAULT_MAX_LIMIT > 0);

    assert_eq!(RefusalCode::QueryShapeRefused.name(), "query_shape_refused");
    assert!(RefusalCode::QueryShapeRefused.is_shape_error());

    assert_eq!(RefusalCode::LimitExceeded.name(), "limit_exceeded");
    assert!(!RefusalCode::LimitExceeded.is_shape_error());

    assert_eq!(RefusalCode::NotAvailable.name(), "not_available");
    assert!(!RefusalCode::NotAvailable.is_shape_error());

    let feature_names = [
        (Feature::JoinUnsupported, "join_unsupported"),
        (Feature::BooleanUnsupported, "boolean_unsupported"),
        (Feature::TextPatternUnsupported, "text_pattern_unsupported"),
        (Feature::OffsetUnsupported, "offset_unsupported"),
        (Feature::CountUnsupported, "count_unsupported"),
        (Feature::RpcUnsupported, "rpc_unsupported"),
        (Feature::WriteUnsupported, "write_unsupported"),
        (Feature::DiscoveryUnsupported, "discovery_unsupported"),
        (Feature::FieldUnsupported, "field_unsupported"),
        (Feature::SqlUnsupported, "sql_unsupported"),
        (Feature::LimitExceeded, "limit_exceeded"),
    ];
    for (feature, expected) in feature_names {
        assert_eq!(feature.name(), expected);
    }
}

#[test]
fn refusal_bodies_are_byte_identical_and_collapsed_for_not_available() {
    let not_available = Refusal::not_available();
    assert!(not_available.is_collapsed());
    assert_eq!(not_available.code, RefusalCode::NotAvailable);
    assert!(not_available.feature.is_none());
    assert_eq!(not_available.body(), r#"{"code":"not_available"}"#);
    assert_eq!(not_available.body(), not_available.to_string());

    let limit = Refusal::limit_exceeded();
    assert!(!limit.is_collapsed());
    assert_eq!(limit.code, RefusalCode::LimitExceeded);
    assert_eq!(limit.feature, Some(Feature::LimitExceeded));
    assert_eq!(
        limit.body(),
        r#"{"code":"limit_exceeded","feature":"limit_exceeded"}"#
    );

    let write_refusal = Refusal::shape(Feature::WriteUnsupported);
    assert!(!write_refusal.is_collapsed());
    assert_eq!(write_refusal.code, RefusalCode::QueryShapeRefused);
    assert_eq!(
        write_refusal.body(),
        r#"{"code":"query_shape_refused","feature":"write_unsupported"}"#
    );
}
