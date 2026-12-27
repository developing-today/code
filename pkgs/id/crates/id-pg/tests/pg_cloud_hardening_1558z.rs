//! Audience-scoped error collapse, HTTP response classification, retryability
//! boundaries, and refusal-body stability tests for `id-pg`
//! (Refs #5805, Refs #13760, Refs #13762).

use id_pg::{Audience, ErrorCode, Failure, Feature, Refusal, RefusalCode, classify_response};

#[test]
fn classify_response_treats_non_json_200_and_non_2xx_as_failures() {
    assert!(classify_response(200, true).is_ok());
    assert!(classify_response(206, true).is_ok());
    assert_eq!(classify_response(200, false), Err(Failure::NonJsonBody));
    assert_eq!(classify_response(401, true), Err(Failure::Status(401)));
    assert_eq!(classify_response(429, true), Err(Failure::Status(429)));
    assert_eq!(classify_response(503, true), Err(Failure::Status(503)));
}

#[test]
fn grantee_audience_collapses_credential_and_type_mapping_errors_to_not_available() {
    assert!(Audience::Owner.is_owner());
    assert!(Audience::Grantee.is_grantee());

    let auth_failure = Failure::Status(403);
    assert!(auth_failure.collapses_for_grantee());

    let owner_err = auth_failure.to_error(Audience::Owner);
    assert_eq!(owner_err.code(), ErrorCode::CredentialUnavailable);
    assert!(!owner_err.code().is_retryable());

    let grantee_err = auth_failure.to_error(Audience::Grantee);
    assert_eq!(grantee_err.code(), ErrorCode::NotAvailable);
    assert!(!grantee_err.has_detail());

    let mapping_failure = Failure::TypeMapping {
        column: "amount".to_owned(),
        declared_type: "numeric".to_owned(),
    };
    let owner_map = mapping_failure.to_error(Audience::Owner);
    assert_eq!(owner_map.code(), ErrorCode::TypeMappingFailed);
    let grantee_map = mapping_failure.to_error(Audience::Grantee);
    assert_eq!(grantee_map.code(), ErrorCode::NotAvailable);
}

#[test]
fn network_and_load_failures_preserve_retryable_codes_for_both_audiences() {
    let cases = [
        (Failure::CapacityLimit, ErrorCode::RateLimited),
        (Failure::Status(429), ErrorCode::RateLimited),
        (Failure::Deadline, ErrorCode::Timeout),
        (Failure::Connection, ErrorCode::AdapterUnavailable),
        (Failure::Status(503), ErrorCode::AdapterUnavailable),
        (Failure::NonJsonBody, ErrorCode::AdapterUnavailable),
    ];

    for (failure, expected) in cases {
        assert!(failure.is_network_or_load());
        assert!(!failure.collapses_for_grantee());
        assert!(expected.is_retryable());
        assert!(!expected.is_client_error());

        for audience in [Audience::Owner, Audience::Grantee] {
            let err = failure.to_error(audience);
            assert_eq!(err.code(), expected);
        }
    }
}

#[test]
fn refusal_constructors_expose_stable_codes_and_collapse_semantics() {
    let shape = Refusal::shape(Feature::RpcUnsupported);
    assert_eq!(shape.code, RefusalCode::QueryShapeRefused);
    assert!(shape.code.is_shape_error());
    assert!(!shape.is_collapsed());
    assert!(shape.body().contains("rpc_unsupported"));

    let limit = Refusal::limit_exceeded();
    assert_eq!(limit.code, RefusalCode::LimitExceeded);
    assert!(!limit.is_collapsed());

    let hidden = Refusal::not_available();
    assert_eq!(hidden.code, RefusalCode::NotAvailable);
    assert!(hidden.is_collapsed());
}
