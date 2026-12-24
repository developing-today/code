//! OAuth 2.0 Token Revocation endpoint policy (RFC 7009) — #25111.
//!
//! Pure conformance core for a revocation endpoint (RFC 7009 §2):
//!
//! * The `token` request parameter is REQUIRED (§2.1); its absence
//!   is an `invalid_request` error (§2.2.1).
//! * `token_type_hint` is OPTIONAL (§2.1). A hint the server does
//!   not recognise MUST NOT cause the request to fail, and when the
//!   hinted token type does not match, the server searches across
//!   all of its supported token types (the hint is an optimisation,
//!   never a filter).
//! * The endpoint responds with HTTP 200 when the token has been
//!   revoked successfully OR when the client submitted an invalid
//!   (unknown or already-revoked) token (§2.2) — revocation is
//!   idempotent from the client's point of view, and the response
//!   does not leak whether the token ever existed.
//! * Revoking a refresh token invalidates every access token that
//!   was issued from it (§2.1: the server SHOULD invalidate all
//!   access tokens based on that refresh token). Revoking an access
//!   token does not invalidate its refresh token.
//! * A token whose type the server does not support revoking is an
//!   `unsupported_token_type` error (§2.2.1).
//!
//! Oracle: RFC 7009 (OAuth 2.0 Token Revocation), as named in
//! #25111.

use std::collections::HashMap;
use std::fmt;

/// The kind of a token presented for revocation.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum TokenKind {
    Access,
    Refresh,
}

impl TokenKind {
    /// The registered `token_type_hint` value (RFC 7009 §2.1,
    /// registry of §4.1.2).
    pub fn hint(self) -> &'static str {
        match self {
            TokenKind::Access => "access_token",
            TokenKind::Refresh => "refresh_token",
        }
    }

    /// Parse a `token_type_hint` value. Unrecognised values return
    /// `None`: per §2.1 a server MUST ignore hints it does not
    /// support rather than fail the request.
    pub fn from_hint(hint: &str) -> Option<TokenKind> {
        match hint {
            "access_token" => Some(TokenKind::Access),
            "refresh_token" => Some(TokenKind::Refresh),
            _ => None,
        }
    }
}

/// One registered token in the revocation store.
#[derive(Clone, Debug, Eq, PartialEq)]
struct TokenRecord {
    kind: TokenKind,
    /// For access tokens: the value of the refresh token they were
    /// issued from, if any (drives the §2.1 cascade).
    issued_from: Option<String>,
    revoked: bool,
}

/// Which lookup path located a presented token — evidence that the
/// hint-miss fallback (§2.1) actually ran.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LookupPath {
    /// Found under the hinted kind.
    HintMatch,
    /// Not under the hinted kind; found by searching the other
    /// supported kind.
    HintMissFallback,
    /// No (usable) hint was given; found by the general search.
    Unhinted,
}

/// The result of processing one revocation request, before it is
/// mapped onto an HTTP response.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RevokeOutcome {
    /// The token existed and is now revoked. `cascaded` lists the
    /// additional token values invalidated by the refresh-token
    /// cascade (§2.1), in registration order.
    Revoked {
        path: LookupPath,
        cascaded: Vec<String>,
    },
    /// The token is unknown or was already revoked. Per §2.2 this
    /// is indistinguishable from success on the wire (HTTP 200).
    UnknownOrAlreadyRevoked,
}

/// A protocol error response (§2.2.1): an error code plus the HTTP
/// status the endpoint answers with.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RevokeError {
    pub error: &'static str,
    pub status: u16,
}

impl fmt::Display for RevokeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (HTTP {})", self.error, self.status)
    }
}

impl std::error::Error for RevokeError {}

/// An in-memory model of the revocation endpoint's token store and
/// request handling.
#[derive(Clone, Debug)]
pub struct RevocationService {
    supported: Vec<TokenKind>,
    tokens: HashMap<String, TokenRecord>,
    registration_order: Vec<String>,
}

impl RevocationService {
    /// A service supporting revocation of the given token kinds.
    pub fn new(supported: Vec<TokenKind>) -> Self {
        RevocationService {
            supported,
            tokens: HashMap::new(),
            registration_order: Vec::new(),
        }
    }

    /// A service supporting both registered token types (§4.1.2).
    pub fn standard() -> Self {
        Self::new(vec![TokenKind::Access, TokenKind::Refresh])
    }

    /// Register a live token. `issued_from` names the refresh token
    /// an access token was issued from (its cascade parent).
    ///
    /// Revocation is monotonic under duplicate or out-of-order replay:
    /// re-registering an already-revoked token never resurrects it, and
    /// registering an access token whose `issued_from` refresh token is
    /// already revoked records it as revoked immediately.
    pub fn register(&mut self, value: &str, kind: TokenKind, issued_from: Option<&str>) {
        let already_revoked = self.tokens.get(value).is_some_and(|r| r.revoked);
        let parent_revoked = kind == TokenKind::Access
            && issued_from.is_some_and(|parent| {
                self.tokens
                    .get(parent)
                    .is_some_and(|r| r.kind == TokenKind::Refresh && r.revoked)
            });
        if !self.tokens.contains_key(value) {
            self.registration_order.push(value.to_string());
        }
        self.tokens.insert(
            value.to_string(),
            TokenRecord {
                kind,
                issued_from: issued_from.map(str::to_string),
                revoked: already_revoked || parent_revoked,
            },
        );
    }

    /// Whether `value` names a token that is currently active
    /// (registered and not revoked).
    pub fn is_active(&self, value: &str) -> bool {
        self.tokens.get(value).map(|r| !r.revoked).unwrap_or(false)
    }

    fn lookup(&self, value: &str, hint: Option<TokenKind>) -> Option<(TokenKind, LookupPath)> {
        let record = self.tokens.get(value)?;
        match hint {
            Some(h) if h == record.kind => Some((record.kind, LookupPath::HintMatch)),
            Some(_) => Some((record.kind, LookupPath::HintMissFallback)),
            None => Some((record.kind, LookupPath::Unhinted)),
        }
    }

    /// Process one revocation request: the presented token value
    /// (already known to be present — see
    /// [`RevocationService::revoke_request`]) and the raw
    /// `token_type_hint` parameter, if any.
    pub fn revoke(
        &mut self,
        value: &str,
        raw_hint: Option<&str>,
    ) -> Result<RevokeOutcome, RevokeError> {
        let hint = raw_hint.and_then(TokenKind::from_hint);
        let (kind, path) = match self.lookup(value, hint) {
            Some(found) => found,
            None => return Ok(RevokeOutcome::UnknownOrAlreadyRevoked),
        };
        if !self.supported.contains(&kind) {
            return Err(RevokeError {
                error: "unsupported_token_type",
                status: 400,
            });
        }
        let Some(record) = self.tokens.get_mut(value) else {
            return Ok(RevokeOutcome::UnknownOrAlreadyRevoked);
        };
        if record.revoked {
            return Ok(RevokeOutcome::UnknownOrAlreadyRevoked);
        }
        record.revoked = true;

        // §2.1 cascade: revoking a refresh token invalidates all
        // access tokens based on it.
        let mut cascaded = Vec::new();
        if kind == TokenKind::Refresh {
            for other in &self.registration_order {
                if other == value {
                    continue;
                }
                if let Some(rec) = self.tokens.get_mut(other) {
                    if rec.kind == TokenKind::Access
                        && rec.issued_from.as_deref() == Some(value)
                        && !rec.revoked
                    {
                        rec.revoked = true;
                        cascaded.push(other.clone());
                    }
                }
            }
        }
        Ok(RevokeOutcome::Revoked { path, cascaded })
    }

    /// Process a full request: the `token` parameter is REQUIRED
    /// (§2.1); a missing or empty token is `invalid_request`.
    pub fn revoke_request(
        &mut self,
        token_param: Option<&str>,
        raw_hint: Option<&str>,
    ) -> Result<RevokeOutcome, RevokeError> {
        match token_param {
            Some(value) if !value.is_empty() => self.revoke(value, raw_hint),
            _ => Err(RevokeError {
                error: "invalid_request",
                status: 400,
            }),
        }
    }
}

/// The HTTP status the endpoint answers for a processed request
/// (§2.2): 200 both for a successful revocation and for an invalid
/// token submission; the error's own status for protocol errors.
pub fn http_status(result: &Result<RevokeOutcome, RevokeError>) -> u16 {
    match result {
        Ok(_) => 200,
        Err(e) => e.status,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reregistering_revoked_token_does_not_resurrect_it() {
        let mut svc = RevocationService::standard();
        svc.register("at-replay", TokenKind::Access, None);
        assert!(matches!(
            svc.revoke_request(Some("at-replay"), None),
            Ok(RevokeOutcome::Revoked { .. })
        ));
        assert!(!svc.is_active("at-replay"));

        // Duplicate/replayed registration must keep revoked state monotonic.
        svc.register("at-replay", TokenKind::Access, None);
        assert!(!svc.is_active("at-replay"));
    }

    #[test]
    fn access_token_registered_after_parent_refresh_revocation_stays_revoked() {
        let mut svc = RevocationService::standard();
        svc.register("rt-1", TokenKind::Refresh, None);
        assert!(matches!(
            svc.revoke_request(Some("rt-1"), Some("refresh_token")),
            Ok(RevokeOutcome::Revoked { .. })
        ));
        assert!(!svc.is_active("rt-1"));

        // Out-of-order replay of a child access token issuance must not activate it.
        svc.register("at-late", TokenKind::Access, Some("rt-1"));
        assert!(!svc.is_active("at-late"));
    }
}
