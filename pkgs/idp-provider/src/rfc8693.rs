//! RFC 8693 OAuth 2.0 Token Exchange — delegation and impersonation
//! guardrails for service-to-service exchange flows (issue #24593).
//!
//! Token exchange (RFC 8693 §2) lets a client present a subject
//! token, optionally with an actor token, and receive a new token
//! that carries the delegation/impersonation semantics in its `act`
//! claim. The guardrails enforced here, before any token is issued:
//!
//! - The grant type is exactly the token-exchange URN; anything
//!   else is not this flow and is rejected outright.
//! - Token type identifiers are the registered URNs of RFC 8693
//!   §3; an unknown `subject_token_type` is rejected, and an actor
//!   token presented without an explicit `actor_token_type` is
//!   rejected — actor validation is never implicit.
//! - The `act` (actor) chain is depth-bounded: a subject token
//!   whose delegation chain already sits at the policy bound cannot
//!   be exchanged into a deeper chain.
//! - Audience is down-scoped only: every requested `resource` /
//!   `audience` value must be one the subject token is already
//!   valid for. An exchange can narrow a token's reach, never
//!   widen it.
//! - Impersonation is opt-in, never a default: an exchange with no
//!   actor token asks the server to impersonate the subject, and
//!   is rejected unless the policy explicitly allows impersonation.
//!   With an actor token the exchange is a delegation and the actor
//!   is recorded in the chain.

/// The token-exchange grant type (RFC 8693 §2.1).
pub const TOKEN_EXCHANGE_GRANT: &str = "urn:ietf:params:oauth:grant-type:token-exchange";

/// Default maximum nesting depth of the `act` delegation chain.
/// A deployment may tighten (or, deliberately, loosen) it through
/// [`ExchangePolicy::max_act_depth`].
pub const DEFAULT_MAX_ACT_DEPTH: u32 = 3;

/// A token type identifier from the RFC 8693 §3 registry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenTypeId {
    AccessToken,
    RefreshToken,
    IdToken,
    Saml1,
    Saml2,
}

impl TokenTypeId {
    /// Parse a token type URN; `None` for anything outside the
    /// registered set.
    pub fn from_urn(urn: &str) -> Option<TokenTypeId> {
        match urn {
            "urn:ietf:params:oauth:token-type:access_token" => Some(TokenTypeId::AccessToken),
            "urn:ietf:params:oauth:token-type:refresh_token" => Some(TokenTypeId::RefreshToken),
            "urn:ietf:params:oauth:token-type:id_token" => Some(TokenTypeId::IdToken),
            "urn:ietf:params:oauth:token-type:saml1" => Some(TokenTypeId::Saml1),
            "urn:ietf:params:oauth:token-type:saml2" => Some(TokenTypeId::Saml2),
            _ => None,
        }
    }
}

/// Why a token-exchange request was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExchangeError {
    /// The grant type is not the token-exchange URN.
    WrongGrantType,
    /// `subject_token_type` is not a registered token type URN.
    UnknownSubjectTokenType,
    /// An actor token was presented without `actor_token_type`.
    MissingActorTokenType,
    /// `actor_token_type` is not a registered token type URN.
    UnknownActorTokenType,
    /// The delegation chain would exceed the policy depth bound.
    DelegationChainTooDeep {
        /// The chain depth the request would produce.
        depth: u32,
        /// The policy bound it exceeded.
        max: u32,
    },
    /// A requested audience is outside the subject token's own
    /// audiences: exchange may down-scope, never widen.
    AudienceNotDownscoped {
        /// The offending requested audience.
        audience: String,
    },
    /// No actor token was presented and policy does not allow
    /// impersonation.
    ImpersonationNotAllowed,
}

/// The server's token-exchange policy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExchangePolicy {
    /// Whether actor-less exchanges (impersonation) may be issued
    /// at all. Default posture is `false`; enabling it is an
    /// explicit deployment decision.
    pub allow_impersonation: bool,
    /// Maximum permitted `act` chain depth of an issued token.
    pub max_act_depth: u32,
}

impl Default for ExchangePolicy {
    fn default() -> Self {
        ExchangePolicy {
            allow_impersonation: false,
            max_act_depth: DEFAULT_MAX_ACT_DEPTH,
        }
    }
}

/// One token-exchange request, reduced to the fields the
/// guardrails decide on. Token values themselves are opaque to
/// this layer; their validation happens in the token layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TokenExchangeRequest {
    /// The request's `grant_type` parameter.
    pub grant_type: String,
    /// The request's `subject_token_type` URN.
    pub subject_token_type: String,
    /// Whether an `actor_token` was presented.
    pub actor_present: bool,
    /// The request's `actor_token_type` URN, when supplied.
    pub actor_token_type: Option<String>,
    /// The `act` chain depth the issued token would carry: the
    /// subject token's own chain depth, plus one when an actor is
    /// being recorded.
    pub resulting_act_depth: u32,
    /// Audiences the subject token is valid for.
    pub subject_audiences: Vec<String>,
    /// Audiences the request asks the new token to carry
    /// (`resource` / `audience` parameters).
    pub requested_audiences: Vec<String>,
}

/// What a permitted exchange represents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExchangeKind {
    /// An actor token was presented: the actor acts for the
    /// subject, and is recorded in the `act` chain.
    Delegation,
    /// No actor token: the new token impersonates the subject.
    /// Reachable only when policy explicitly allows it.
    Impersonation,
}

/// Evaluate one exchange request against the policy. Returns the
/// exchange kind on success; on failure, the first guardrail that
/// refused it, in check order: grant, subject type, actor type,
/// chain depth, audience down-scoping, impersonation gate.
pub fn evaluate(
    req: &TokenExchangeRequest,
    policy: &ExchangePolicy,
) -> Result<ExchangeKind, ExchangeError> {
    if req.grant_type != TOKEN_EXCHANGE_GRANT {
        return Err(ExchangeError::WrongGrantType);
    }
    if TokenTypeId::from_urn(&req.subject_token_type).is_none() {
        return Err(ExchangeError::UnknownSubjectTokenType);
    }
    if req.actor_present {
        match &req.actor_token_type {
            None => return Err(ExchangeError::MissingActorTokenType),
            Some(urn) => {
                if TokenTypeId::from_urn(urn).is_none() {
                    return Err(ExchangeError::UnknownActorTokenType);
                }
            }
        }
    }
    if req.resulting_act_depth > policy.max_act_depth {
        return Err(ExchangeError::DelegationChainTooDeep {
            depth: req.resulting_act_depth,
            max: policy.max_act_depth,
        });
    }
    for audience in &req.requested_audiences {
        if !req.subject_audiences.iter().any(|a| a == audience) {
            return Err(ExchangeError::AudienceNotDownscoped {
                audience: audience.clone(),
            });
        }
    }
    if req.actor_present {
        Ok(ExchangeKind::Delegation)
    } else if policy.allow_impersonation {
        Ok(ExchangeKind::Impersonation)
    } else {
        Err(ExchangeError::ImpersonationNotAllowed)
    }
}
