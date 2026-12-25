//! The authorizer's OIDC relying party (#13710): the authorization-code
//! flow with PKCE, served as the `/login/oidc/...` routes of
//! [`crate::login_authorizer::LoginAuthorizer`].
//!
//! `id-core`'s [`id_core::oidc_login`] builds and checks the values that
//! cross the network (the authorization URL, the token request body,
//! the ID Token checks). This module holds the state between the two
//! legs on the server and leaves the network itself to an
//! [`OidcProvider`] the deployment supplies
//! ([`crate::oidc_http::HttpOidcProvider`] is the HTTPS one, built from
//! the provider's discovery document):
//!
//! * Start makes a fresh PKCE verifier, `state` and `nonce`, keeps the
//!   verifier and nonce under `state`, and answers with the URL to send
//!   the user agent to. The verifier never leaves the server, so a
//!   leaked authorization code is useless to anyone else.
//! * Finish takes the `state` and `code` the provider redirected back
//!   with. The `state` is single-use and expires with the challenge
//!   lifetime; a guessed or replayed one is refused before anything
//!   goes to the provider. The code is exchanged for an ID Token, which
//!   is validated against the provider's JWKS, the configured issuer
//!   and client id, and the nonce held for that `state`.
//!
//! A valid token yields only the `(iss, sub)` account pointer
//! ([`AuthenticatedAccount`]). The authorizer turns it into the same
//! single-use login session the OPAQUE routes issue, which can enrol
//! a first binding for an unbound account and nothing else (#5885
//! invariants 2 and 5).

use std::fmt;

use anyhow::{Context as _, Result, anyhow, bail};
use id_core::login_binding::AuthenticatedAccount;
use id_core::oidc_login::{
    AuthorizationRequest, IdTokenPolicy, Jwks, Pkce, token_request_body, validate_id_token,
};
use serde_json::Value as Json;

/// Largest token-endpoint response read, in bytes.
pub const MAX_TOKEN_RESPONSE_BYTES: usize = 64 * 1024;

/// The network legs of the flow, supplied by the deployment. An
/// implementation talks to one provider: the token endpoint and the
/// JWKS URI from that provider's discovery document.
pub trait OidcProvider: Send + Sync {
    /// POST `body` (`application/x-www-form-urlencoded`) to the token
    /// endpoint and return the response body.
    ///
    /// # Errors
    ///
    /// Any transport failure. A provider error answer may be returned
    /// as a body instead; it is refused when parsed.
    fn exchange_code(&self, body: &str) -> Result<String>;

    /// The provider's current JWKS document. An implementation may
    /// cache it; it is fetched again on every finish otherwise.
    ///
    /// # Errors
    ///
    /// Any transport failure.
    fn jwks(&self) -> Result<String>;
}

/// What this relying party is registered as at the provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OidcConfig {
    /// The provider's authorization endpoint.
    pub authorization_endpoint: String,
    /// The registered redirect URI the provider sends the code to.
    pub redirect_uri: String,
    /// The exact issuer, the client id the token's audience must hold,
    /// and the clock leeway.
    pub policy: IdTokenPolicy,
}

impl OidcConfig {
    /// Check the configuration is usable before serving with it.
    ///
    /// # Errors
    ///
    /// An empty field, or an endpoint, redirect URI or issuer that is
    /// not `https` (plain `http` is accepted only for a loopback host,
    /// as RFC 8252 allows for native clients and tests), or a fragment
    /// in the authorization endpoint or the redirect URI (OAuth
    /// redirect URIs must not contain one).
    pub fn validate(&self) -> Result<()> {
        if self.policy.client_id.is_empty() {
            bail!("OIDC client id is empty");
        }
        if self.policy.leeway_secs > id_core::oidc_login::MAX_LEEWAY_SECS {
            bail!(
                "OIDC clock leeway of {} s is over the {} s limit",
                self.policy.leeway_secs,
                id_core::oidc_login::MAX_LEEWAY_SECS
            );
        }
        for (what, url) in [
            ("authorization endpoint", &self.authorization_endpoint),
            ("redirect URI", &self.redirect_uri),
            ("issuer", &self.policy.issuer),
        ] {
            if !secure_url(url) {
                bail!("OIDC {what} must be an https URL (or http on a loopback host)");
            }
        }
        if self.authorization_endpoint.contains('#') {
            bail!("OIDC authorization endpoint must not contain a fragment");
        }
        if self.redirect_uri.contains('#') {
            bail!("OIDC redirect URI must not contain a fragment");
        }
        Ok(())
    }
}

/// Whether `url` is `https`, or `http` on a loopback host.
pub(crate) fn secure_url(url: &str) -> bool {
    if let Some(rest) = url.strip_prefix("https://") {
        return !rest.is_empty();
    }
    url.strip_prefix("http://").is_some_and(|rest| {
        let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
        let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
        let host = if host.starts_with('[') {
            host.split_once(']').map_or(host, |(inner, _)| inner)
        } else {
            host.split(':').next().unwrap_or_default()
        };
        matches!(host, "localhost" | "127.0.0.1" | "[::1")
    })
}

/// A started login, held under its `state` until finish.
pub(crate) struct PendingOidc {
    pkce: Pkce,
    nonce: String,
    pub(crate) expires_at: u64,
}

impl fmt::Debug for PendingOidc {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PendingOidc")
            .field("expires_at", &self.expires_at)
            .finish_non_exhaustive()
    }
}

/// The configured relying party: its registration and network legs.
pub(crate) struct OidcRelyingParty {
    config: OidcConfig,
    provider: Box<dyn OidcProvider>,
}

impl OidcRelyingParty {
    pub(crate) fn new(config: OidcConfig, provider: Box<dyn OidcProvider>) -> Result<Self> {
        config.validate()?;
        Ok(Self { config, provider })
    }

    /// A fresh authorization request: the URL, its `state`, and what
    /// to hold under that `state`.
    pub(crate) fn start(&self, expires_at: u64) -> (String, String, PendingOidc) {
        let pkce = Pkce::generate();
        let request = AuthorizationRequest::new(
            &self.config.authorization_endpoint,
            &self.config.policy.client_id,
            &self.config.redirect_uri,
            &pkce,
        );
        let url = request.url();
        (
            url,
            request.state,
            PendingOidc {
                pkce,
                nonce: request.nonce,
                expires_at,
            },
        )
    }

    /// Exchange `code` and validate the ID Token it yields against the
    /// nonce held for this login.
    pub(crate) fn finish(
        &self,
        pending: &PendingOidc,
        code: &str,
        now: u64,
    ) -> Result<AuthenticatedAccount> {
        if code.is_empty() {
            bail!("OIDC authorization code is empty");
        }
        let body = token_request_body(
            code,
            &self.config.redirect_uri,
            &self.config.policy.client_id,
            &pending.pkce,
        );
        let response = self
            .provider
            .exchange_code(&body)
            .context("OIDC token exchange failed")?;
        let id_token = id_token_of(&response)?;
        let jwks = self.provider.jwks().context("OIDC JWKS fetch failed")?;
        let jwks = Jwks::parse(&jwks).map_err(|err| anyhow!("OIDC JWKS rejected: {err}"))?;
        validate_id_token(&id_token, &jwks, &self.config.policy, &pending.nonce, now)
            .map_err(|err| anyhow!("OIDC login failed: {err}"))
    }
}

/// The `id_token` of a token-endpoint response. An `error` answer, a
/// body that is not a JSON object, or a missing token is refused.
fn id_token_of(response: &str) -> Result<String> {
    if response.len() > MAX_TOKEN_RESPONSE_BYTES {
        bail!("OIDC token response is too large");
    }
    let parsed: Json = serde_json::from_str(response)
        .map_err(|_err| anyhow!("OIDC token response is not JSON"))?;
    let Some(object) = parsed.as_object() else {
        bail!("OIDC token response is not a JSON object");
    };
    if let Some(error) = object.get("error").and_then(Json::as_str) {
        bail!("OIDC provider refused the code: {error}");
    }
    object
        .get("id_token")
        .and_then(Json::as_str)
        .map(str::to_owned)
        .ok_or_else(|| anyhow!("OIDC token response carries no id_token"))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn config() -> OidcConfig {
        OidcConfig {
            authorization_endpoint: "https://accounts.example/authorize".to_owned(),
            redirect_uri: "https://id.example/login/oidc/callback".to_owned(),
            policy: IdTokenPolicy {
                issuer: "https://accounts.example".to_owned(),
                client_id: "id-client".to_owned(),
                leeway_secs: 60,
            },
        }
    }

    #[test]
    fn configuration_needs_secure_urls_and_a_client_id() {
        assert!(config().validate().is_ok());
        let mut loopback = config();
        loopback.redirect_uri = "http://127.0.0.1:8123/callback".to_owned();
        assert!(loopback.validate().is_ok());
        loopback.redirect_uri = "http://localhost/callback".to_owned();
        assert!(loopback.validate().is_ok());

        let mut plain = config();
        plain.authorization_endpoint = "http://accounts.example/authorize".to_owned();
        assert!(plain.validate().is_err());
        let mut fragment = config();
        fragment.authorization_endpoint = "https://accounts.example/authorize#section".to_owned();
        assert!(fragment.validate().is_err());
        let mut sneaky = config();
        sneaky.redirect_uri = "http://localhost.evil.example/callback".to_owned();
        assert!(sneaky.validate().is_err());
        let mut userinfo = config();
        userinfo.redirect_uri = "http://localhost@evil.example/callback".to_owned();
        assert!(userinfo.validate().is_err());
        let mut no_client = config();
        no_client.policy.client_id = String::new();
        assert!(no_client.validate().is_err());
        let mut skewed = config();
        skewed.policy.leeway_secs = id_core::oidc_login::MAX_LEEWAY_SECS;
        assert!(skewed.validate().is_ok());
        skewed.policy.leeway_secs += 1;
        assert!(skewed.validate().is_err());
    }

    #[test]
    fn redirect_uri_must_not_carry_a_fragment() {
        // #23865: the fragment rejection that already guards the
        // authorization endpoint covers the redirect URI too — OAuth
        // redirect URIs must not contain a fragment, and the value is
        // registered and matched verbatim, never stripped.
        let mut fragment = config();
        fragment.redirect_uri = "https://id.example/login/oidc/callback#section".to_owned();
        let refused = fragment.validate().unwrap_err();
        assert!(refused.to_string().contains("redirect URI"));
        assert!(refused.to_string().contains("fragment"));

        assert!(config().validate().is_ok());
        let mut loopback = config();
        loopback.redirect_uri = "http://127.0.0.1:8123/callback".to_owned();
        assert!(loopback.validate().is_ok());
        loopback.redirect_uri = "http://localhost/callback".to_owned();
        assert!(loopback.validate().is_ok());
    }

    #[test]
    fn token_responses_must_carry_an_id_token() {
        assert_eq!(
            id_token_of(r#"{"access_token":"a","id_token":"x.y.z"}"#).unwrap(),
            "x.y.z"
        );
        let refused = id_token_of(r#"{"error":"invalid_grant"}"#).unwrap_err();
        assert!(refused.to_string().contains("invalid_grant"));
        assert!(id_token_of(r#"{"access_token":"a"}"#).is_err());
        assert!(id_token_of("[]").is_err());
        assert!(id_token_of("not json").is_err());
        let huge = format!(
            r#"{{"id_token":"{}"}}"#,
            "a".repeat(MAX_TOKEN_RESPONSE_BYTES)
        );
        assert!(id_token_of(&huge).is_err());
    }
}
