//! Integration contract tests for the `id_pg` error and refusal surface
//! (the `error` and `refusal` modules are private on current main; the
//! types are re-exported at the crate root).
//!
//! Covers `classify_response`, §6.2 grantee error collapse byte-identity,
//! owner diagnostic visibility, retryable vs client-error classification,
//! and JSON escaping for `TypeMapping` errors.

use id_pg::{AdapterError, Audience, ErrorCode, Failure, classify_response};
use id_pg::{Feature, Refusal, RefusalCode};

#[test]
fn classify_response_distinguishes_2xx_json_from_non_json_and_non_2xx() {
    assert_eq!(classify_response(200, true), Ok(()));
    assert_eq!(classify_response(204, true), Ok(()));
    assert_eq!(classify_response(299, true), Ok(()));
    assert_eq!(classify_response(200, false), Err(Failure::NonJsonBody));
    assert_eq!(classify_response(201, false), Err(Failure::NonJsonBody));
    assert_eq!(classify_response(302, true), Err(Failure::Status(302)));
    assert_eq!(classify_response(401, true), Err(Failure::Status(401)));
    assert_eq!(classify_response(429, false), Err(Failure::Status(429)));
    assert_eq!(classify_response(503, false), Err(Failure::Status(503)));
}

#[test]
fn grantee_collapse_produces_byte_identical_not_available_bodies() {
    let pre_network = Failure::Refused(Refusal::not_available()).to_error(Audience::Grantee);
    assert_eq!(pre_network.code(), ErrorCode::NotAvailable);
    assert!(!pre_network.has_detail());
    let expected_body = pre_network.body();
    assert_eq!(expected_body, r#"{"code":"not_available"}"#);

    for status in [400_u16, 401, 403, 404, 409, 422] {
        let failure = Failure::Status(status);
        assert!(failure.collapses_for_grantee());

        let grantee_err: AdapterError = failure.to_error(Audience::Grantee);
        assert_eq!(grantee_err.code(), ErrorCode::NotAvailable);
        assert!(!grantee_err.has_detail());
        assert_eq!(grantee_err.body(), expected_body);
        assert_eq!(format!("{grantee_err}"), expected_body);
    }

    // Owner sees CredentialUnavailable with diagnostic detail for 401/403.
    for auth_status in [401_u16, 403] {
        let owner_err = Failure::Status(auth_status).to_error(Audience::Owner);
        assert_eq!(owner_err.code(), ErrorCode::CredentialUnavailable);
        assert!(owner_err.has_detail());
        assert!(owner_err.body().contains(&format!("HTTP {auth_status}")));
    }
}

#[test]
fn load_and_transport_failures_map_to_retryable_codes_with_owner_only_detail() {
    let cases = [
        (Failure::Status(429), ErrorCode::RateLimited, true),
        (Failure::CapacityLimit, ErrorCode::RateLimited, true),
        (Failure::Deadline, ErrorCode::Timeout, true),
        (Failure::Connection, ErrorCode::AdapterUnavailable, true),
        (Failure::Status(503), ErrorCode::AdapterUnavailable, true),
        (Failure::Status(302), ErrorCode::AdapterUnavailable, false),
        (Failure::NonJsonBody, ErrorCode::AdapterUnavailable, false),
    ];

    for (failure, expected_code, expected_network_or_load) in cases {
        assert_eq!(failure.is_network_or_load(), expected_network_or_load);
        assert!(!failure.collapses_for_grantee());

        let grantee = failure.to_error(Audience::Grantee);
        assert_eq!(grantee.code(), expected_code);
        assert!(!grantee.has_detail());
        assert!(grantee.code().is_retryable());
        assert!(!grantee.code().is_client_error());

        let owner = failure.to_error(Audience::Owner);
        assert_eq!(owner.code(), expected_code);
        assert!(owner.has_detail());
    }
}

#[test]
fn audience_and_refusal_code_helpers_and_type_mapping_escaping() {
    assert!(Audience::Owner.is_owner());
    assert!(!Audience::Owner.is_grantee());
    assert_eq!(Audience::Owner.as_str(), "owner");

    assert!(Audience::Grantee.is_grantee());
    assert!(!Audience::Grantee.is_owner());
    assert_eq!(Audience::Grantee.as_str(), "grantee");

    let shape = Refusal::shape(Feature::JoinUnsupported);
    assert!(shape.code.is_shape_error());
    assert!(!shape.is_collapsed());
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

    let mapped = Failure::TypeMapping {
        column: "col\"a\\b".to_owned(),
        declared_type: "int\n4".to_owned(),
    }
    .to_error(Audience::Grantee);
    assert_eq!(mapped.code(), ErrorCode::TypeMappingFailed);
    assert!(!mapped.code().is_retryable());
    assert!(!mapped.code().is_client_error());
    assert!(!mapped.has_detail());
    assert_eq!(
        mapped.body(),
        r#"{"code":"type_mapping_failed","column":"col\"a\\b","type":"int\n4"}"#
    );
}
