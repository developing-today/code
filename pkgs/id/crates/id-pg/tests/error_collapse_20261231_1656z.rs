//! Additive PostgREST error classification and §6.2 grantee collapse
//! contract tests for `id-pg` (`Refs #13762`, `Refs #5805`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_pg::{Audience, ErrorCode, Failure, Refusal, RefusalCode, classify_response};

#[test]
fn classify_response_treats_non_json_2xx_and_non_2xx_as_failures() {
    assert_eq!(classify_response(200, true), Ok(()));
    assert_eq!(classify_response(206, true), Ok(()));
    assert_eq!(classify_response(200, false), Err(Failure::NonJsonBody));
    assert_eq!(classify_response(204, false), Err(Failure::NonJsonBody));
    assert_eq!(classify_response(401, true), Err(Failure::Status(401)));
    assert_eq!(classify_response(429, true), Err(Failure::Status(429)));
    assert_eq!(classify_response(503, false), Err(Failure::Status(503)));
}

#[test]
fn grantee_collapse_produces_byte_identical_not_available_bodies() {
    let pre_network = Failure::Refused(Refusal {
        code: RefusalCode::NotAvailable,
        feature: None,
    });
    let expected_body = pre_network.to_error(Audience::Grantee).body();
    assert_eq!(expected_body, r#"{"code":"not_available"}"#);

    for status in [400u16, 401, 403, 404, 422] {
        let failure = Failure::Status(status);
        assert!(failure.collapses_for_grantee());

        let grantee_err = failure.to_error(Audience::Grantee);
        assert_eq!(grantee_err.code(), ErrorCode::NotAvailable);
        assert!(!grantee_err.has_detail());
        assert_eq!(grantee_err.body(), expected_body);
        assert_eq!(grantee_err.to_string(), expected_body);
    }

    // Owner sees real credential_unavailable code + diagnostic detail for 401/403.
    let owner_401 = Failure::Status(401).to_error(Audience::Owner);
    assert_eq!(owner_401.code(), ErrorCode::CredentialUnavailable);
    assert!(owner_401.has_detail());
    assert!(owner_401.body().contains("401"));

    let owner_403 = Failure::Status(403).to_error(Audience::Owner);
    assert_eq!(owner_403.code(), ErrorCode::CredentialUnavailable);
    assert!(owner_403.has_detail());
    assert!(owner_403.body().contains("403"));
}

#[test]
fn retryability_load_shedding_and_type_mapping_diagnostics_are_consistent() {
    assert!(Audience::Owner.is_owner());
    assert!(!Audience::Owner.is_grantee());
    assert_eq!(Audience::Owner.as_str(), "owner");
    assert!(Audience::Grantee.is_grantee());
    assert!(!Audience::Grantee.is_owner());
    assert_eq!(Audience::Grantee.as_str(), "grantee");

    for failure in [
        Failure::Status(429),
        Failure::Status(500),
        Failure::Status(503),
        Failure::Deadline,
        Failure::Connection,
        Failure::CapacityLimit,
    ] {
        assert!(failure.is_network_or_load());
        assert!(!failure.collapses_for_grantee());
        let err = failure.to_error(Audience::Grantee);
        assert!(err.code().is_retryable());
        assert!(!err.code().is_client_error());
        assert!(!err.has_detail());
    }

    let tm = Failure::TypeMapping {
        column: "created_at".to_owned(),
        declared_type: "timestamptz".to_owned(),
    };
    let tm_err = tm.to_error(Audience::Grantee);
    assert_eq!(tm_err.code(), ErrorCode::TypeMappingFailed);
    assert!(!tm_err.code().is_retryable());
    assert!(!tm_err.has_detail());
    assert_eq!(
        tm_err.body(),
        r#"{"code":"type_mapping_failed","column":"created_at","type":"timestamptz"}"#
    );
}
