//! RFC 7523 JWT bearer client authentication + grant assertions.
//!
//! RFC 7523 profiles JWTs as (a) client authentication at the token
//! endpoint (`private_key_jwt`, §3) and (b) authorization grants
//! (`urn:ietf:params:oauth:grant-type:jwt-bearer`, §4). Both uses
//! share a claim-validation core, implemented here as pure checks
//! over already-verified claims: signature verification happens in
//! the provider's JWT layer (see `jwt_alg_confusion` tests); this
//! module enforces the RFC 7523 processing rules of issue #24953:
//!
//! - `private_key_jwt`: `iss` MUST equal `sub`, and both MUST be the
//!   `client_id` of the client authenticating (RFC 7523 §3, OIDC
//!   Core §9); `aud` MUST identify exactly this authorization
//!   server's token endpoint; `exp` is REQUIRED and the assertion
//!   MUST be short-lived; `jti` is REQUIRED and MUST NOT be replayed
//!   within its validity window.
//! - jwt-bearer grant: `iss` MUST be a trusted issuer, `aud` MUST
//!   identify exactly this authorization server, `exp` REQUIRED and
//!   short-lived, `sub` identifies the resource owner on whose
//!   behalf the grant is presented.
//!
//! Every rejection is the token-endpoint client-authentication
//! failure of RFC 6749 §5.2: `invalid_client`.

use std::collections::HashMap;

/// Maximum assertion lifetime, in seconds: an assertion whose
/// `exp` is further than this beyond the validation instant (or
/// beyond its `iat`, when present) is not short-lived (issue
/// #24953's "short exp bounds").
pub const MAX_ASSERTION_LIFETIME_SECS: i64 = 300;

/// The claims of one JWT assertion, after signature verification.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AssertionClaims {
    pub iss: Option<String>,
    pub sub: Option<String>,
    /// `aud`: one value, or several when the JWT used the array form.
    pub aud: Vec<String>,
    pub exp: Option<i64>,
    pub iat: Option<i64>,
    pub jti: Option<String>,
}

/// Why an assertion was rejected. Every variant is reported to the
/// client as the single OAuth error code `invalid_client`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AssertionError {
    MissingIssuer,
    MissingSubject,
    MissingExpiry,
    MissingJwtId,
    /// `iss`/`sub` do not name the authenticating client.
    ClientMismatch,
    /// `iss` is not a trusted grant issuer.
    UntrustedIssuer,
    /// `aud` does not exactly identify the expected audience.
    AudienceMismatch,
    /// `exp` is at or before the validation instant.
    Expired,
    /// The assertion's lifetime exceeds the short bound.
    LifetimeTooLong,
    /// `iat` is after `exp`, or in the future.
    IssuedInFuture,
    /// This `jti` was already presented for this client/issuer.
    Replay,
}

impl AssertionError {
    /// The RFC 6749 §5.2 error code for every assertion rejection.
    pub fn oauth_error(&self) -> &'static str {
        "invalid_client"
    }
}

/// Replay cache for assertion `jti` values, keyed by the presenting
/// client (for `private_key_jwt`) or issuer (for grants): a `jti`
/// is single-use per presenter until the assertion that carried it
/// expires (RFC 7523 §3: the `jti` MUST be unique within the
/// assertion's validity window).
#[derive(Clone, Debug, Default)]
pub struct JtiReplayCache {
    seen: HashMap<(String, String), i64>,
}

impl JtiReplayCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Drop entries whose assertion expiry has passed by `now`;
    /// called on every check so the cache stays window-bounded.
    fn prune(&mut self, now: i64) {
        self.seen.retain(|_, exp| *exp > now);
    }

    /// True when `(presenter, jti)` was already recorded and its
    /// assertion has not yet expired.
    pub fn is_replay(&mut self, presenter: &str, jti: &str, now: i64) -> bool {
        self.prune(now);
        self.seen
            .contains_key(&(presenter.to_owned(), jti.to_owned()))
    }

    /// Record `(presenter, jti)` as used until `exp`. Returns
    /// [`AssertionError::Replay`] without recording when it is
    /// already present.
    pub fn check_and_record(
        &mut self,
        presenter: &str,
        jti: &str,
        exp: i64,
        now: i64,
    ) -> Result<(), AssertionError> {
        if self.is_replay(presenter, jti, now) {
            return Err(AssertionError::Replay);
        }
        self.seen
            .insert((presenter.to_owned(), jti.to_owned()), exp);
        Ok(())
    }
}

/// The shared claim checks: expiry present, unexpired, short-lived;
/// `iat` (when present) sane; audience an exact match.
fn check_common(
    claims: &AssertionClaims,
    expected_audience: &str,
    now: i64,
) -> Result<i64, AssertionError> {
    let exp = claims.exp.ok_or(AssertionError::MissingExpiry)?;
    if exp <= now {
        return Err(AssertionError::Expired);
    }
    if exp - now > MAX_ASSERTION_LIFETIME_SECS {
        return Err(AssertionError::LifetimeTooLong);
    }
    if let Some(iat) = claims.iat {
        if iat > now {
            return Err(AssertionError::IssuedInFuture);
        }
        if iat > exp || exp - iat > MAX_ASSERTION_LIFETIME_SECS {
            return Err(AssertionError::LifetimeTooLong);
        }
    }
    // Exact audience matching: at least one value, and every value
    // is exactly the expected audience string (no prefix, suffix,
    // or additional-audience tolerance).
    if claims.aud.is_empty() || claims.aud.iter().any(|a| a != expected_audience) {
        return Err(AssertionError::AudienceMismatch);
    }
    Ok(exp)
}

/// Validate a `private_key_jwt` client assertion (RFC 7523 §3)
/// presented by `client_id` at `token_endpoint`, and record its
/// `jti` in `cache` so a replay of the same assertion is rejected.
pub fn validate_client_assertion(
    claims: &AssertionClaims,
    client_id: &str,
    token_endpoint: &str,
    cache: &mut JtiReplayCache,
    now: i64,
) -> Result<(), AssertionError> {
    let iss = claims.iss.as_deref().ok_or(AssertionError::MissingIssuer)?;
    let sub = claims
        .sub
        .as_deref()
        .ok_or(AssertionError::MissingSubject)?;
    // private_key_jwt: iss == sub == client_id.
    if iss != client_id || sub != client_id {
        return Err(AssertionError::ClientMismatch);
    }
    let exp = check_common(claims, token_endpoint, now)?;
    let jti = claims
        .jti
        .as_deref()
        .filter(|j| !j.is_empty())
        .ok_or(AssertionError::MissingJwtId)?;
    cache.check_and_record(client_id, jti, exp, now)
}

/// Validate a jwt-bearer grant assertion (RFC 7523 §4): `iss` must
/// be in `trusted_issuers`, `aud` must exactly identify this
/// authorization server (`audience`), `sub` (the resource owner)
/// must be present, and the `jti`, when present, must not replay.
/// Returns the grant subject on success.
pub fn validate_grant_assertion(
    claims: &AssertionClaims,
    trusted_issuers: &[&str],
    audience: &str,
    cache: &mut JtiReplayCache,
    now: i64,
) -> Result<String, AssertionError> {
    let iss = claims.iss.as_deref().ok_or(AssertionError::MissingIssuer)?;
    if !trusted_issuers.contains(&iss) {
        return Err(AssertionError::UntrustedIssuer);
    }
    let sub = claims
        .sub
        .as_deref()
        .filter(|s| !s.is_empty())
        .ok_or(AssertionError::MissingSubject)?;
    let exp = check_common(claims, audience, now)?;
    if let Some(jti) = claims.jti.as_deref().filter(|j| !j.is_empty()) {
        cache.check_and_record(iss, jti, exp, now)?;
    }
    Ok(sub.to_owned())
}
