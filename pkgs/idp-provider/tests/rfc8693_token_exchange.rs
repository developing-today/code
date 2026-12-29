//! RFC 8693 token-exchange guardrail conformance tests (issue
//! #24593). Oracles: RFC 8693 §2.1 — the grant type is
//! `urn:ietf:params:oauth:grant-type:token-exchange` and token
//! types are the §3 registered URNs; RFC 8693 §2.2 / §4 — the
//! actor token distinguishes delegation (actor recorded in `act`)
//! from impersonation. Issue guardrails: explicit actor_token
//! validation, bounded `act` chain depth, audience down-scoping
//! only, impersonation strictly opt-in.

use idp_provider::rfc8693::{
    ExchangeError, ExchangeKind, ExchangePolicy, TokenExchangeRequest, TokenTypeId, evaluate,
};

const ACCESS: &str = "urn:ietf:params:oauth:token-type:access_token";

fn delegation_request() -> TokenExchangeRequest {
    TokenExchangeRequest {
        grant_type: "urn:ietf:params:oauth:grant-type:token-exchange".to_string(),
        subject_token_type: ACCESS.to_string(),
        actor_present: true,
        actor_token_type: Some(ACCESS.to_string()),
        resulting_act_depth: 1,
        subject_audiences: vec!["api://orders".to_string(), "api://billing".to_string()],
        requested_audiences: vec!["api://orders".to_string()],
    }
}

#[test]
fn delegation_with_actor_is_permitted() {
    assert_eq!(
        evaluate(&delegation_request(), &ExchangePolicy::default()),
        Ok(ExchangeKind::Delegation)
    );
}

#[test]
fn wrong_grant_type_is_rejected() {
    let mut req = delegation_request();
    req.grant_type = "authorization_code".to_string();
    assert_eq!(
        evaluate(&req, &ExchangePolicy::default()),
        Err(ExchangeError::WrongGrantType)
    );
}

#[test]
fn unknown_subject_token_type_is_rejected() {
    let mut req = delegation_request();
    req.subject_token_type = "urn:example:token-type:mystery".to_string();
    assert_eq!(
        evaluate(&req, &ExchangePolicy::default()),
        Err(ExchangeError::UnknownSubjectTokenType)
    );
    // The registered set parses; everything else does not.
    assert_eq!(
        TokenTypeId::from_urn("urn:ietf:params:oauth:token-type:refresh_token"),
        Some(TokenTypeId::RefreshToken)
    );
    assert_eq!(TokenTypeId::from_urn("access_token"), None);
}

#[test]
fn actor_token_requires_explicit_actor_token_type() {
    let mut req = delegation_request();
    req.actor_token_type = None;
    assert_eq!(
        evaluate(&req, &ExchangePolicy::default()),
        Err(ExchangeError::MissingActorTokenType)
    );
    req.actor_token_type = Some("urn:example:nope".to_string());
    assert_eq!(
        evaluate(&req, &ExchangePolicy::default()),
        Err(ExchangeError::UnknownActorTokenType)
    );
}

#[test]
fn act_chain_depth_is_bounded() {
    let policy = ExchangePolicy::default();
    let mut req = delegation_request();
    req.resulting_act_depth = policy.max_act_depth;
    assert_eq!(evaluate(&req, &policy), Ok(ExchangeKind::Delegation));
    req.resulting_act_depth = policy.max_act_depth + 1;
    assert_eq!(
        evaluate(&req, &policy),
        Err(ExchangeError::DelegationChainTooDeep {
            depth: policy.max_act_depth + 1,
            max: policy.max_act_depth,
        })
    );
}

#[test]
fn audience_may_only_downscope() {
    let policy = ExchangePolicy::default();
    // Requesting a subset (or nothing) is fine.
    let mut req = delegation_request();
    req.requested_audiences = vec![];
    assert_eq!(evaluate(&req, &policy), Ok(ExchangeKind::Delegation));
    // Requesting an audience the subject token does not carry is
    // a widening attempt and is rejected, naming the audience.
    req.requested_audiences = vec!["api://admin".to_string()];
    assert_eq!(
        evaluate(&req, &policy),
        Err(ExchangeError::AudienceNotDownscoped {
            audience: "api://admin".to_string(),
        })
    );
}

#[test]
fn impersonation_is_rejected_unless_policy_allows_it() {
    let mut req = delegation_request();
    req.actor_present = false;
    req.actor_token_type = None;
    req.resulting_act_depth = 0;
    // Default policy: impersonation is not allowed.
    assert_eq!(
        evaluate(&req, &ExchangePolicy::default()),
        Err(ExchangeError::ImpersonationNotAllowed)
    );
    // Explicitly enabled: the exchange is an impersonation.
    let allowing = ExchangePolicy {
        allow_impersonation: true,
        ..ExchangePolicy::default()
    };
    assert_eq!(evaluate(&req, &allowing), Ok(ExchangeKind::Impersonation));
}
