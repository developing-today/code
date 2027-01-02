//! Contract tests for `id_pg` error classification and §6.2 grantee collapse
//! (#5805, #13762).
//!
//! Verifies `classify_response`, `ErrorCode` retryable/client classification,
//! owner vs. grantee error bodies across 4xx/5xx/redirect/load/mapping
//! failures, byte-identical grantee collapse for 401/403/404/refused-unlisted,
//! and `Refusal` fail-closed JSON deserialization.

use id_pg::{
    Audience, ErrorCode, Failure, Feature, Refusal, RefusalCode, classify_response,
};

#[test]
fn classify_response_treats_non_json_2xx_and_non_2xx_as_failures() {
    assert_eq!(classify_response(200, true), Ok(()));
    assert_eq!(classify_response(206, true), Ok(()));
    assert_eq!(classify_response(299, true), Ok(()));

    assert_eq!(classify_response(200, false), Err(Failure::NonJsonBody));
    assert_eq!(classify_response(204, false), Err(Failure::NonJsonBody));

    assert_eq!(classify_response(302, true), Err(Failure::Status(302)));
    assert_eq!(classify_response(401, true), Err(Failure::Status(401)));
    assert_eq!(classify_response(429, false), Err(Failure::Status(429)));
    assert_eq!(classify_response(503, true), Err(Failure::Status(503)));
}

#[test]
fn grantee_collapses_auth_and_grant_errors_to_byte_identical_not_available() {
    let pre_network = Failure::Refused(Refusal::not_available()).to_error(Audience::Grantee);
    assert_eq!(pre_network.code(), ErrorCode::NotAvailable);
    assert!(!pre_network.has_detail());
    assert_eq!(pre_network.body(), r#"{"code":"not_available"}"#);

    for status in [400u16, 401, 403, 404, 410, 422, 451] {
        let failure = Failure::Status(status);
        assert!(failure.collapses_for_grantee());
        let grantee = failure.to_error(Audience::Grantee);
        assert_eq!(grantee.code(), ErrorCode::NotAvailable);
        assert!(!grantee.has_detail());
        assert_eq!(grantee.body(), pre_network.body());

        let owner = failure.to_error(Audience::Owner);
        assert!(owner.has_detail());
        if matches!(status, 401 | 403) {
            assert_eq!(owner.code(), ErrorCode::CredentialUnavailable);
        } else {
            assert_eq!(owner.code(), ErrorCode::NotAvailable);
        }
    }
}

#[test]
fn retryable_load_and_transport_failures_hide_detail_from_grantee() {
    let cases = [
        (Failure::Status(429), ErrorCode::RateLimited, "rate_limited"),
        (Failure::CapacityLimit, ErrorCode::RateLimited, "rate_limited"),
        (Failure::Deadline, ErrorCode::Timeout, "timeout"),
        (Failure::Connection, ErrorCode::AdapterUnavailable, "adapter_unavailable"),
        (Failure::Status(503), ErrorCode::AdapterUnavailable, "adapter_unavailable"),
    ];

    for (failure, expected_code, expected_name) in cases {
        assert!(failure.is_network_or_load());
        assert!(!failure.collapses_for_grantee());
        assert!(expected_code.is_retryable());
        assert!(!expected_code.is_client_error());
        assert_eq!(expected_code.name(), expected_name);

        let owner = failure.to_error(Audience::Owner);
        assert_eq!(owner.code(), expected_code);
        assert!(owner.has_detail());

        let grantee = failure.to_error(Audience::Grantee);
        assert_eq!(grantee.code(), expected_code);
        assert!(!grantee.has_detail());
        assert_eq!(grantee.body(), format!("{{"code":"{expected_name}"}}"));
    }

    let redirect_grantee = Failure::Status(302).to_error(Audience::Grantee);
    assert_eq!(redirect_grantee.code(), ErrorCode::AdapterUnavailable);
    assert!(!redirect_grantee.has_detail());
    assert!(Failure::Status(302).to_error(Audience::Owner).has_detail());
}

#[test]
fn type_mapping_and_refusals_emit_stable_bodies_without_leaking_values() -> Result<(), Box<dyn std::error::Error>> {
    let mapping_failure = Failure::TypeMapping {
        column: "amount".to_owned(),
        declared_type: "numeric".to_owned(),
    };
    let owner = mapping_failure.to_error(Audience::Owner);
    let grantee = mapping_failure.to_error(Audience::Grantee);
    assert_eq!(owner, grantee);
    assert_eq!(grantee.code(), ErrorCode::TypeMappingFailed);
    assert!(!grantee.has_detail());
    assert_eq!(
        grantee.body(),
        r#"{"code":"type_mapping_failed","column":"amount","type":"numeric"}"#
    );

    let shape = Refusal::shape(Feature::JoinUnsupported);
    assert!(shape.code.is_shape_error());
    assert!(!shape.is_collapsed());
    assert_eq!(ErrorCode::from(RefusalCode::QueryShapeRefused), ErrorCode::QueryShapeRefused);
    assert_eq!(ErrorCode::from(RefusalCode::LimitExceeded), ErrorCode::LimitExceeded);
    assert_eq!(ErrorCode::from(RefusalCode::NotAvailable), ErrorCode::NotAvailable);
    assert_eq!(
        Failure::Refused(shape.clone()).to_error(Audience::Grantee).body(),
        shape.body()
    );

    let bad_refusal = r#"{"code":"NotAvailable","feature":null,"secret":"leaked"}"#;
    assert!(serde_json::from_str::<Refusal>(bad_refusal).is_err());
    Ok(())
}
