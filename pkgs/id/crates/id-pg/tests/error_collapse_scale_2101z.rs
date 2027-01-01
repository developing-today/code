//! Integration tests for `id-pg` HTTP classification, retryable/load error
//! mapping, and grantee §6.2 byte-identical collapse (`#5805`, `#13762`, `#13760`).

use id_pg::{
    AdapterError, Audience, ErrorCode, Failure, Feature, Refusal, RefusalCode, classify_response,
};

#[test]
fn classify_response_separates_json_success_non_json_2xx_and_non_2xx() {
    for status in [200_u16, 201, 204, 206, 299] {
        assert_eq!(classify_response(status, true), Ok(()));
        assert_eq!(classify_response(status, false), Err(Failure::NonJsonBody));
    }
    for status in [199_u16, 301, 302, 400, 401, 403, 404, 429, 500, 503] {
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
fn error_code_retryable_client_error_and_wire_names_are_consistent() {
    let cases = [
        (
            ErrorCode::QueryShapeRefused,
            "query_shape_refused",
            false,
            true,
        ),
        (ErrorCode::LimitExceeded, "limit_exceeded", false, true),
        (ErrorCode::NotAvailable, "not_available", false, true),
        (
            ErrorCode::CredentialUnavailable,
            "credential_unavailable",
            false,
            false,
        ),
        (ErrorCode::RateLimited, "rate_limited", true, false),
        (ErrorCode::Timeout, "timeout", true, false),
        (
            ErrorCode::AdapterUnavailable,
            "adapter_unavailable",
            true,
            false,
        ),
        (
            ErrorCode::TypeMappingFailed,
            "type_mapping_failed",
            false,
            false,
        ),
    ];

    for (code, wire, retryable, client_err) in cases {
        assert_eq!(code.name(), wire);
        assert_eq!(code.is_retryable(), retryable);
        assert_eq!(code.is_client_error(), client_err);
    }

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
fn audience_helpers_and_owner_only_detail_gating() {
    assert!(Audience::Owner.is_owner());
    assert!(!Audience::Owner.is_grantee());
    assert_eq!(Audience::Owner.as_str(), "owner");

    assert!(!Audience::Grantee.is_owner());
    assert!(Audience::Grantee.is_grantee());
    assert_eq!(Audience::Grantee.as_str(), "grantee");

    let owner_err = Failure::Deadline.to_error(Audience::Owner);
    let grantee_err = Failure::Deadline.to_error(Audience::Grantee);
    assert_eq!(owner_err.code(), ErrorCode::Timeout);
    assert_eq!(grantee_err.code(), ErrorCode::Timeout);
    assert!(owner_err.has_detail());
    assert!(!grantee_err.has_detail());
    assert_eq!(grantee_err.body(), r#"{"code":"timeout"}"#);
}

#[test]
fn grantee_collapse_produces_byte_identical_not_available_bodies() {
    let expected_body = r#"{"code":"not_available"}"#;
    let collapsed_failures = [
        Failure::Refused(Refusal::not_available()),
        Failure::Status(400),
        Failure::Status(401),
        Failure::Status(403),
        Failure::Status(404),
        Failure::Status(410),
        Failure::Status(422),
    ];

    for failure in collapsed_failures {
        let grantee: AdapterError = failure.to_error(Audience::Grantee);
        assert_eq!(grantee.code(), ErrorCode::NotAvailable);
        assert_eq!(grantee.feature, None);
        assert!(!grantee.has_detail());
        assert_eq!(grantee.body(), expected_body);
        assert_eq!(format!("{grantee}"), expected_body);
    }

    // Owner still distinguishes 401/403 as credential_unavailable with diagnostic detail.
    for auth_status in [401_u16, 403] {
        let failure = Failure::Status(auth_status);
        assert!(failure.collapses_for_grantee());
        let owner = failure.to_error(Audience::Owner);
        assert_eq!(owner.code(), ErrorCode::CredentialUnavailable);
        assert!(owner.has_detail());
        assert!(owner.body().contains(&format!("HTTP {auth_status}")));
    }
}

#[test]
fn load_timeout_and_transport_failures_map_to_retryable_codes() {
    let cases = [
        (Failure::Status(429), ErrorCode::RateLimited, true, false),
        (Failure::CapacityLimit, ErrorCode::RateLimited, true, false),
        (Failure::Deadline, ErrorCode::Timeout, true, false),
        (
            Failure::Connection,
            ErrorCode::AdapterUnavailable,
            true,
            false,
        ),
        (
            Failure::Status(500),
            ErrorCode::AdapterUnavailable,
            true,
            false,
        ),
        (
            Failure::Status(503),
            ErrorCode::AdapterUnavailable,
            true,
            false,
        ),
        (
            Failure::NonJsonBody,
            ErrorCode::AdapterUnavailable,
            false,
            false,
        ),
        (
            Failure::Status(302),
            ErrorCode::AdapterUnavailable,
            false,
            false,
        ),
    ];

    for (failure, expected_code, expected_net_load, expected_collapse) in cases {
        assert_eq!(failure.is_network_or_load(), expected_net_load);
        assert_eq!(failure.collapses_for_grantee(), expected_collapse);
        let grantee = failure.to_error(Audience::Grantee);
        let owner = failure.to_error(Audience::Owner);
        assert_eq!(grantee.code(), expected_code);
        assert_eq!(owner.code(), expected_code);
        assert!(grantee.code().is_retryable());
        assert!(!grantee.has_detail());
        assert!(owner.has_detail());
    }
}

#[test]
fn type_mapping_failure_reports_column_and_declared_type_only() {
    let failure = Failure::TypeMapping {
        column: "created_at".to_owned(),
        declared_type: "timestamptz".to_owned(),
    };
    assert!(!failure.is_network_or_load());
    assert!(!failure.collapses_for_grantee());

    let grantee = failure.to_error(Audience::Grantee);
    let owner = failure.to_error(Audience::Owner);
    assert_eq!(grantee, owner);
    assert_eq!(grantee.code(), ErrorCode::TypeMappingFailed);
    assert!(!grantee.has_detail());
    assert_eq!(
        grantee.body(),
        r#"{"code":"type_mapping_failed","column":"created_at","type":"timestamptz"}"#
    );
}

#[test]
fn refusal_constructors_wire_format_and_serde_deny_unknown_fields() {
    let shape = Refusal::shape(Feature::JoinUnsupported);
    assert!(shape.code.is_shape_error());
    assert!(!shape.is_collapsed());
    assert_eq!(
        shape.body(),
        r#"{"code":"query_shape_refused","feature":"join_unsupported"}"#
    );

    let limit = Refusal::limit_exceeded();
    assert_eq!(
        limit.body(),
        r#"{"code":"limit_exceeded","feature":"limit_exceeded"}"#
    );

    let collapsed = Refusal::not_available();
    assert!(collapsed.is_collapsed());
    assert_eq!(collapsed.body(), r#"{"code":"not_available"}"#);

    let encoded = match serde_json::to_string(&shape) {
        Ok(s) => s,
        Err(err) => {
            assert!(false, "expected Refusal serialization: {err}");
            return;
        }
    };
    let decoded: Refusal = match serde_json::from_str(&encoded) {
        Ok(v) => v,
        Err(err) => {
            assert!(false, "expected Refusal round-trip: {err}");
            return;
        }
    };
    assert_eq!(decoded, shape);

    let unknown = r#"{"code":"NotAvailable","feature":null,"extra":"rejected"}"#;
    assert!(serde_json::from_str::<Refusal>(unknown).is_err());
}
