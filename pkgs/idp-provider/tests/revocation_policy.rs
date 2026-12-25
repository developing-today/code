//! Conformance tests for the RFC 7009 revocation endpoint policy.
//! Oracle: RFC 7009 (OAuth 2.0 Token Revocation), as named in
//! #25111.

use idp_provider::revocation_policy::{
    LookupPath, RevocationService, RevokeOutcome, TokenKind, http_status,
};

fn service_with_access() -> RevocationService {
    let mut svc = RevocationService::standard();
    svc.register("at-1", TokenKind::Access, None);
    svc
}

#[test]
fn revoking_a_valid_token_returns_200_and_deactivates_it() {
    let mut svc = service_with_access();
    let result = svc.revoke_request(Some("at-1"), None);
    assert_eq!(http_status(&result), 200);
    assert!(matches!(
        result,
        Ok(RevokeOutcome::Revoked {
            path: LookupPath::Unhinted,
            ..
        })
    ));
    assert!(!svc.is_active("at-1"));
}

#[test]
fn revocation_is_idempotent_and_unknown_tokens_also_return_200() {
    // RFC 7009 §2.2: HTTP 200 if the token has been revoked
    // successfully OR if the client submitted an invalid token.
    let mut svc = service_with_access();
    let first = svc.revoke_request(Some("at-1"), None);
    assert!(matches!(first, Ok(RevokeOutcome::Revoked { .. })));
    assert_eq!(http_status(&first), 200);
    // Second revocation of the same token: still 200.
    let again = svc.revoke_request(Some("at-1"), None);
    assert_eq!(again, Ok(RevokeOutcome::UnknownOrAlreadyRevoked));
    assert_eq!(http_status(&again), 200);
    // A token that never existed: still 200, no state change.
    let unknown = svc.revoke_request(Some("never-issued"), None);
    assert_eq!(unknown, Ok(RevokeOutcome::UnknownOrAlreadyRevoked));
    assert_eq!(http_status(&unknown), 200);
}

#[test]
fn hint_miss_falls_back_across_token_types() {
    // RFC 7009 §2.1: on a token_type_hint miss the server searches
    // all supported token types.
    let mut svc = RevocationService::standard();
    svc.register("rt-1", TokenKind::Refresh, None);
    // The client guesses access_token; the token is a refresh token.
    let result = svc.revoke_request(Some("rt-1"), Some("access_token"));
    assert_eq!(
        result,
        Ok(RevokeOutcome::Revoked {
            path: LookupPath::HintMissFallback,
            cascaded: Vec::new(),
        })
    );
    assert!(!svc.is_active("rt-1"));
    // A correct hint takes the direct path.
    svc.register("at-9", TokenKind::Access, None);
    let result = svc.revoke_request(Some("at-9"), Some("access_token"));
    assert!(matches!(
        result,
        Ok(RevokeOutcome::Revoked {
            path: LookupPath::HintMatch,
            ..
        })
    ));
}

#[test]
fn unsupported_hint_values_are_ignored_not_fatal() {
    // RFC 7009 §2.1: a hint the server does not support MUST NOT
    // cause the request to fail.
    let mut svc = service_with_access();
    let result = svc.revoke_request(Some("at-1"), Some("some_future_token_type"));
    assert_eq!(http_status(&result), 200);
    assert!(!svc.is_active("at-1"));
}

#[test]
fn refresh_token_revocation_cascades_to_derived_access_tokens() {
    // RFC 7009 §2.1: revoking a refresh token invalidates all
    // access tokens based on it.
    let mut svc = RevocationService::standard();
    svc.register("rt-1", TokenKind::Refresh, None);
    svc.register("at-a", TokenKind::Access, Some("rt-1"));
    svc.register("at-b", TokenKind::Access, Some("rt-1"));
    svc.register("rt-2", TokenKind::Refresh, None);
    svc.register("at-c", TokenKind::Access, Some("rt-2"));

    let result = svc.revoke_request(Some("rt-1"), Some("refresh_token"));
    assert_eq!(
        result,
        Ok(RevokeOutcome::Revoked {
            path: LookupPath::HintMatch,
            cascaded: vec!["at-a".to_string(), "at-b".to_string()],
        })
    );
    assert!(!svc.is_active("rt-1"));
    assert!(!svc.is_active("at-a"));
    assert!(!svc.is_active("at-b"));
    // The unrelated grant family is untouched.
    assert!(svc.is_active("rt-2"));
    assert!(svc.is_active("at-c"));
}

#[test]
fn access_token_revocation_does_not_cascade_upwards() {
    let mut svc = RevocationService::standard();
    svc.register("rt-1", TokenKind::Refresh, None);
    svc.register("at-a", TokenKind::Access, Some("rt-1"));
    let result = svc.revoke_request(Some("at-a"), None);
    assert!(matches!(result, Ok(RevokeOutcome::Revoked { .. })));
    assert!(!svc.is_active("at-a"));
    assert!(svc.is_active("rt-1"));
}

#[test]
fn missing_token_parameter_is_invalid_request() {
    // RFC 7009 §2.1: the token parameter is REQUIRED; §2.2.1 names
    // the error.
    let mut svc = service_with_access();
    for missing in [None, Some("")] {
        let result = svc.revoke_request(missing, None);
        let err = result.expect_err("missing token must be an error");
        assert_eq!(err.error, "invalid_request");
        assert_eq!(err.status, 400);
    }
    assert!(svc.is_active("at-1"));
}

#[test]
fn unsupported_token_type_is_a_named_error() {
    // RFC 7009 §2.2.1: unsupported_token_type.
    let mut svc = RevocationService::new(vec![TokenKind::Access]);
    svc.register("rt-1", TokenKind::Refresh, None);
    let result = svc.revoke_request(Some("rt-1"), None);
    let err = result.expect_err("unsupported type must be an error");
    assert_eq!(err.error, "unsupported_token_type");
    assert_eq!(err.status, 400);
    // The failed request must not revoke anything.
    assert!(svc.is_active("rt-1"));
}
