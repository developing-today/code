#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_pg::{Audience, ErrorCode, Failure, Feature, Refusal, RefusalCode, classify_response};

#[test]
fn error_codes_and_refusal_conversions_have_stable_names() {
    assert_eq!(ErrorCode::QueryShapeRefused.name(), "query_shape_refused");
    assert_eq!(ErrorCode::LimitExceeded.name(), "limit_exceeded");
    assert_eq!(ErrorCode::NotAvailable.name(), "not_available");
    assert_eq!(
        ErrorCode::CredentialUnavailable.name(),
        "credential_unavailable"
    );
    assert_eq!(ErrorCode::RateLimited.name(), "rate_limited");
    assert_eq!(ErrorCode::Timeout.name(), "timeout");
    assert_eq!(ErrorCode::AdapterUnavailable.name(), "adapter_unavailable");
    assert_eq!(ErrorCode::TypeMappingFailed.name(), "type_mapping_failed");

    assert_eq!(
        ErrorCode::from(RefusalCode::QueryShapeRefused),
        ErrorCode::QueryShapeRefused
    );
    assert_eq!(
        ErrorCode::from(RefusalCode::LimitExceeded),
        ErrorCode::LimitExceeded
    );
    assert_eq!(
        ErrorCode::from(RefusalCode::NotAvailable),
        ErrorCode::NotAvailable
    );
}

#[test]
fn classify_response_and_audience_mapping_cover_success_and_failures() {
    assert!(classify_response(200, true).is_ok());
    assert_eq!(classify_response(200, false), Err(Failure::NonJsonBody));
    assert_eq!(classify_response(429, true), Err(Failure::Status(429)));
    assert_eq!(classify_response(503, true), Err(Failure::Status(503)));

    let refused = Failure::Refused(Refusal::shape(Feature::JoinUnsupported));
    let owner_err = refused.to_error(Audience::Owner);
    let grantee_err = refused.to_error(Audience::Grantee);
    assert_eq!(owner_err.code, ErrorCode::QueryShapeRefused);
    assert_eq!(grantee_err.code, ErrorCode::QueryShapeRefused);
    assert!(owner_err.body().contains("query_shape_refused"));

    let mapping_failure = Failure::TypeMapping {
        column: "amount".to_owned(),
        declared_type: "numeric".to_owned(),
    };
    assert_eq!(
        mapping_failure.to_error(Audience::Owner).code,
        ErrorCode::TypeMappingFailed
    );
}
