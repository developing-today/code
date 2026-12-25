//! RFC 9207 `iss` response-parameter conformance tests (issue
//! #24566). Oracles: RFC 9207 §2 — when discovery advertises
//! `authorization_response_iss_parameter_supported`, the response
//! MUST carry `iss` and the client MUST NOT proceed without it;
//! validation is an exact string match against the expected
//! issuer. RFC 9207 §3 — the metadata parameter defaults to
//! `false` when absent.

use idp_provider::rfc9207::{CallbackDecision, IssError, IssPolicy, evaluate_callback};

const ISSUER: &str = "https://auth.example.com";

fn supported() -> IssPolicy {
    IssPolicy::from_discovery(ISSUER, Some(true))
}

fn unsupported() -> IssPolicy {
    IssPolicy::from_discovery(ISSUER, Some(false))
}

#[test]
fn supported_server_requires_iss() {
    assert_eq!(supported().validate(None), Err(IssError::MissingIss));
    assert_eq!(
        evaluate_callback(&supported(), None),
        CallbackDecision::Reject(IssError::MissingIss)
    );
}

#[test]
fn exact_iss_match_proceeds() {
    assert_eq!(supported().validate(Some(ISSUER)), Ok(()));
    assert_eq!(
        evaluate_callback(&supported(), Some(ISSUER)),
        CallbackDecision::Proceed
    );
}

#[test]
fn mismatched_iss_is_rejected_with_both_values() {
    let other = "https://other.example.com";
    assert_eq!(
        supported().validate(Some(other)),
        Err(IssError::IssMismatch {
            expected: ISSUER.to_string(),
            received: other.to_string(),
        })
    );
}

#[test]
fn match_is_exact_no_normalization() {
    // Trailing slash, case, and scheme differences all fail: the
    // comparison is byte-for-byte, never normalized.
    for near in [
        "https://auth.example.com/",
        "https://AUTH.example.com",
        "http://auth.example.com",
        "https://auth.example.com ",
        "",
    ] {
        assert!(
            matches!(
                supported().validate(Some(near)),
                Err(IssError::IssMismatch { .. })
            ),
            "near-miss {near:?} must be rejected"
        );
    }
}

#[test]
fn unsupported_server_does_not_require_iss() {
    assert_eq!(unsupported().validate(None), Ok(()));
    assert_eq!(
        evaluate_callback(&unsupported(), None),
        CallbackDecision::Proceed
    );
    // Absent metadata defaults to unsupported (RFC 9207 §3).
    let defaulted = IssPolicy::from_discovery(ISSUER, None);
    assert!(!defaulted.iss_parameter_supported);
    assert_eq!(defaulted.validate(None), Ok(()));
}

#[test]
fn unsupported_server_still_rejects_a_mismatched_iss() {
    // A volunteered iss that names a different server is mix-up
    // evidence even when the parameter was never advertised.
    assert!(matches!(
        unsupported().validate(Some("https://evil.example.com")),
        Err(IssError::IssMismatch { .. })
    ));
    assert_eq!(unsupported().validate(Some(ISSUER)), Ok(()));
}
