//! Integration tests for `id-pg` audience-aware error collapse, HTTP response
//! classification, retryability/client-error taxonomy, and `Refusal` wire-body
//! byte-identity (Refs #13762, #5805, #13760).

use id_pg::{Audience, ErrorCode, Failure, Feature, Refusal, RefusalCode, classify_response};

#[test]
fn classify_response_enforces_2xx_json_contract() {
    for status in [200_u16, 201, 204, 206, 299] {
        assert_eq!(classify_response(status, true), Ok(()));
        assert_eq!(classify_response(status, false), Err(Failure::NonJsonBody));
    }

    for status in [100_u16, 301, 302, 400, 401, 403, 404, 429, 500, 502, 503] {
        assert_eq!(
            classify_response(status, true),
            Err(Failure::Status(status))
        );
        assert_eq!(
            classify_response(status, false),
            Err(Failure::Status(status))
        );
    }
}

#[test]
fn grantee_collapses_auth_and_client_4xx_to_byte_identical_not_available() {
    let pre_network_body = Failure::Refused(Refusal::not_available())
        .to_error(Audience::Grantee)
        .body();
    assert_eq!(pre_network_body, r#"{"code":"not_available"}"#);

    for status in [400_u16, 401, 403, 404, 406, 409, 422, 428, 430, 499] {
        let failure = Failure::Status(status);
        assert!(failure.collapses_for_grantee());
        assert!(!failure.is_network_or_load());

        let grantee_err = failure.to_error(Audience::Grantee);
        assert_eq!(grantee_err.code(), ErrorCode::NotAvailable);
        assert!(!grantee_err.has_detail());
        assert_eq!(grantee_err.body(), pre_network_body);
        assert_eq!(format!("{grantee_err}"), pre_network_body);

        let owner_err = failure.to_error(Audience::Owner);
        assert!(owner_err.has_detail());
        let expected_owner_code = if status == 401 || status == 403 {
            ErrorCode::CredentialUnavailable
        } else {
            ErrorCode::NotAvailable
        };
        assert_eq!(owner_err.code(), expected_owner_code);
        assert!(owner_err.body().contains(&format!("HTTP {status}")));
    }
}

#[test]
fn load_network_and_redirect_failures_preserve_codes_and_strip_grantee_details() {
    let cases = [
        (Failure::Status(429), ErrorCode::RateLimited, true),
        (Failure::CapacityLimit, ErrorCode::RateLimited, true),
        (Failure::Deadline, ErrorCode::Timeout, true),
        (Failure::Connection, ErrorCode::AdapterUnavailable, true),
        (Failure::Status(500), ErrorCode::AdapterUnavailable, true),
        (Failure::Status(503), ErrorCode::AdapterUnavailable, true),
        (Failure::Status(302), ErrorCode::AdapterUnavailable, false),
        (Failure::NonJsonBody, ErrorCode::AdapterUnavailable, false),
        (Failure::Status(101), ErrorCode::AdapterUnavailable, false),
    ];

    for (failure, expected_code, expected_net_or_load) in cases {
        assert_eq!(failure.is_network_or_load(), expected_net_or_load);
        assert!(!failure.collapses_for_grantee());

        let grantee_err = failure.to_error(Audience::Grantee);
        assert_eq!(grantee_err.code(), expected_code);
        assert!(!grantee_err.has_detail());
        assert_eq!(
            grantee_err.body(),
            format!(r#"{{"code":"{}"}}"#, expected_code.name())
        );

        let owner_err = failure.to_error(Audience::Owner);
        assert_eq!(owner_err.code(), expected_code);
        assert!(owner_err.has_detail());
        assert!(owner_err.body().contains(r#""detail":"#));
    }
}

#[test]
fn error_code_taxonomy_audience_labels_and_type_mapping_escaping() {
    assert!(Audience::Owner.is_owner());
    assert!(!Audience::Owner.is_grantee());
    assert_eq!(Audience::Owner.as_str(), "owner");

    assert!(Audience::Grantee.is_grantee());
    assert!(!Audience::Grantee.is_owner());
    assert_eq!(Audience::Grantee.as_str(), "grantee");

    let all_codes = [
        (
            ErrorCode::QueryShapeRefused,
            false,
            true,
            "query_shape_refused",
        ),
        (ErrorCode::LimitExceeded, false, true, "limit_exceeded"),
        (ErrorCode::NotAvailable, false, true, "not_available"),
        (
            ErrorCode::CredentialUnavailable,
            false,
            false,
            "credential_unavailable",
        ),
        (ErrorCode::RateLimited, true, false, "rate_limited"),
        (ErrorCode::Timeout, true, false, "timeout"),
        (
            ErrorCode::AdapterUnavailable,
            true,
            false,
            "adapter_unavailable",
        ),
        (
            ErrorCode::TypeMappingFailed,
            false,
            false,
            "type_mapping_failed",
        ),
    ];

    for (code, retryable, client_error, wire_name) in all_codes {
        assert_eq!(code.is_retryable(), retryable);
        assert_eq!(code.is_client_error(), client_error);
        assert_eq!(code.name(), wire_name);
        // No code is simultaneously retryable and a client error.
        assert!(!(code.is_retryable() && code.is_client_error()));
    }

    let type_err = Failure::TypeMapping {
        column: "meta\"col".to_owned(),
        declared_type: "jsonb".to_owned(),
    };
    let owner_type = type_err.to_error(Audience::Owner);
    let grantee_type = type_err.to_error(Audience::Grantee);
    assert_eq!(owner_type, grantee_type);
    assert_eq!(owner_type.code(), ErrorCode::TypeMappingFailed);
    assert!(!owner_type.has_detail());
    assert_eq!(
        owner_type.body(),
        r#"{"code":"type_mapping_failed","column":"meta\"col","type":"jsonb"}"#
    );
}

#[test]
fn refusal_variants_map_faithfully_to_adapter_errors_for_both_audiences() {
    let shape_refusal = Refusal::shape(Feature::JoinUnsupported);
    assert!(shape_refusal.code.is_shape_error());
    assert!(!shape_refusal.is_collapsed());
    assert_eq!(
        ErrorCode::from(RefusalCode::QueryShapeRefused),
        ErrorCode::QueryShapeRefused
    );

    let limit_refusal = Refusal::limit_exceeded();
    assert!(!limit_refusal.code.is_shape_error());
    assert!(!limit_refusal.is_collapsed());
    assert_eq!(
        ErrorCode::from(RefusalCode::LimitExceeded),
        ErrorCode::LimitExceeded
    );

    let collapsed_refusal = Refusal::not_available();
    assert!(collapsed_refusal.is_collapsed());
    assert_eq!(
        ErrorCode::from(RefusalCode::NotAvailable),
        ErrorCode::NotAvailable
    );

    for refusal in [shape_refusal, limit_refusal, collapsed_refusal] {
        let owner_err = Failure::Refused(refusal.clone()).to_error(Audience::Owner);
        let grantee_err = Failure::Refused(refusal.clone()).to_error(Audience::Grantee);
        assert_eq!(owner_err, grantee_err);
        assert!(!owner_err.has_detail());
        assert_eq!(owner_err.body(), refusal.body());
    }
}
