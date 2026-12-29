//! Integration tests for `id_pg` error classification and grantee collapse (#13762).

use std::error::Error;

use id_pg::{Audience, ErrorCode, Failure, RefusalCode, classify_response};

#[test]
fn classify_response_distinguishes_json_2xx_non_json_2xx_and_non_2xx() {
    assert_eq!(classify_response(200, true), Ok(()));
    assert_eq!(classify_response(206, true), Ok(()));
    assert_eq!(classify_response(200, false), Err(Failure::NonJsonBody));
    assert_eq!(classify_response(204, false), Err(Failure::NonJsonBody));
    assert_eq!(classify_response(302, true), Err(Failure::Status(302)));
    assert_eq!(classify_response(401, true), Err(Failure::Status(401)));
    assert_eq!(classify_response(429, false), Err(Failure::Status(429)));
    assert_eq!(classify_response(503, false), Err(Failure::Status(503)));
}

#[test]
fn audience_and_error_code_predicates_match_wire_contract() {
    assert!(Audience::Owner.is_owner());
    assert!(!Audience::Owner.is_grantee());
    assert_eq!(Audience::Owner.as_str(), "owner");

    assert!(Audience::Grantee.is_grantee());
    assert!(!Audience::Grantee.is_owner());
    assert_eq!(Audience::Grantee.as_str(), "grantee");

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

    assert!(ErrorCode::RateLimited.is_retryable());
    assert!(ErrorCode::Timeout.is_retryable());
    assert!(ErrorCode::AdapterUnavailable.is_retryable());
    assert!(!ErrorCode::NotAvailable.is_retryable());
    assert!(!ErrorCode::TypeMappingFailed.is_retryable());

    assert!(ErrorCode::QueryShapeRefused.is_client_error());
    assert!(ErrorCode::LimitExceeded.is_client_error());
    assert!(ErrorCode::NotAvailable.is_client_error());
    assert!(!ErrorCode::RateLimited.is_client_error());
    assert!(!ErrorCode::CredentialUnavailable.is_client_error());
}

#[test]
fn grantee_collapse_produces_byte_identical_not_available_without_detail() {
    let collapsed_statuses = [400_u16, 401, 403, 404, 422, 451];
    let baseline = Failure::Status(404).to_error(Audience::Grantee);
    assert_eq!(baseline.code(), ErrorCode::NotAvailable);
    assert!(!baseline.has_detail());
    assert_eq!(baseline.body(), r#"{"code":"not_available"}"#);
    assert_eq!(baseline.to_string(), baseline.body());
    assert!(baseline.source().is_none());

    for status in collapsed_statuses {
        let failure = Failure::Status(status);
        assert!(failure.collapses_for_grantee());
        assert!(!failure.is_network_or_load());

        let grantee_err = failure.to_error(Audience::Grantee);
        assert_eq!(grantee_err.code(), ErrorCode::NotAvailable);
        assert!(!grantee_err.has_detail());
        assert_eq!(grantee_err.body(), baseline.body());

        let owner_err = failure.to_error(Audience::Owner);
        assert!(owner_err.has_detail());
        if status == 401 || status == 403 {
            assert_eq!(owner_err.code(), ErrorCode::CredentialUnavailable);
        } else {
            assert_eq!(owner_err.code(), ErrorCode::NotAvailable);
        }
    }
}

#[test]
fn load_timeout_and_type_mapping_failures_preserve_codes_and_strip_grantee_detail() {
    let load_cases = [
        (Failure::Status(429), ErrorCode::RateLimited),
        (Failure::CapacityLimit, ErrorCode::RateLimited),
        (Failure::Deadline, ErrorCode::Timeout),
        (Failure::Connection, ErrorCode::AdapterUnavailable),
        (Failure::Status(502), ErrorCode::AdapterUnavailable),
    ];

    for (failure, expected_code) in load_cases {
        assert!(failure.is_network_or_load());
        assert!(!failure.collapses_for_grantee());

        let owner_err = failure.to_error(Audience::Owner);
        let grantee_err = failure.to_error(Audience::Grantee);
        assert_eq!(owner_err.code(), expected_code);
        assert_eq!(grantee_err.code(), expected_code);
        assert!(owner_err.has_detail());
        assert!(!grantee_err.has_detail());
    }

    let type_err = Failure::TypeMapping {
        column: "amount".to_owned(),
        declared_type: "numeric".to_owned(),
    }
    .to_error(Audience::Grantee);
    assert_eq!(type_err.code(), ErrorCode::TypeMappingFailed);
    assert!(!type_err.has_detail());
    assert_eq!(
        type_err.body(),
        r#"{"code":"type_mapping_failed","column":"amount","type":"numeric"}"#
    );
}
