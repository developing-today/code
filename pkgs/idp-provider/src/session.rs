//! Account-management sessions (#13972 §4, #16655): the minimal
//! authenticated session layer the provider has deliberately
//! avoided until now, scoped to exactly one job — account
//! management acts (pending-claim approvals today; passkey and
//! factor-policy ceremonies build on it later).
//!
//! A session is established by completing a door login with an
//! `active` identity (the local door, or a federated door): the
//! login's redirect response carries the session as an HttpOnly
//! cookie bound to the account the identity resolved to. It is a
//! short-lived, provider-issued, account-bound credential — NOT a
//! general-purpose login session for relying parties; tokens for
//! apps remain the authorization-code + PKCE flow.
//!
//! Sessions live in memory, like authorization codes: a provider
//! restart ends every session, and re-establishing one is just
//! another door login. Establishment is rate-limited per identity
//! (see [`SESSION_ESTABLISH_LIMIT`]) so a stolen door credential
//! cannot mint sessions unboundedly; the account surface applies
//! its own limit on top (see `account.rs`).

use crate::factors::Factor;
use crate::registry::{now_unix, random_b64url};
use std::collections::HashMap;
use std::sync::Mutex;

/// Cookie carrying the account session token.
pub const ACCOUNT_SESSION_COOKIE: &str = "__Host-idp_account_session";
/// Sessions are short-lived: ten minutes is ample for an approval
/// act and bounds the value of a leaked cookie.
pub const SESSION_TTL_SECS: i64 = 600;
/// Session establishments allowed per identity per window.
pub const SESSION_ESTABLISH_LIMIT: u32 = 10;
pub const SESSION_ESTABLISH_WINDOW_SECS: i64 = 60;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    /// The account this session acts for — the account the
    /// establishing identity resolved to at login time.
    pub account_id: String,
    /// The identity (`provider:subject`) that established the
    /// session by completing a door login as `active`.
    pub identity_key: String,
    pub expires_at: i64,
    /// The sign-in factors the establishing sign-in satisfied, in
    /// the order presented (#13974 slice 2): one for a single-factor
    /// sign-in, two for a completed two-factor sign-in. Changing or
    /// clearing an active factor policy requires a session whose
    /// factors satisfy that policy. Empty when the establishing path
    /// recorded none, which never satisfies a policy.
    pub factors: Vec<Factor>,
}

/// In-memory session store. Poisoned locks fail closed: lookups
/// miss and creation returns `None`, so a broken store denies the
/// account surface rather than waving it through.
#[derive(Default)]
pub struct SessionStore {
    sessions: Mutex<HashMap<String, Session>>,
}

impl SessionStore {
    pub fn new() -> Self {
        SessionStore {
            sessions: Mutex::new(HashMap::new()),
        }
    }

    /// Mint a session for `account_id`, established by
    /// `identity_key`. Returns the bearer token, or `None` when the
    /// store is unavailable.
    pub fn create(&self, account_id: &str, identity_key: &str) -> Option<String> {
        self.create_with_ttl(account_id, identity_key, Vec::new(), SESSION_TTL_SECS)
    }

    /// `create`, recording the factors the establishing sign-in
    /// satisfied (#13974 slice 2).
    pub fn create_with_factors(
        &self,
        account_id: &str,
        identity_key: &str,
        factors: Vec<Factor>,
    ) -> Option<String> {
        self.create_with_ttl(account_id, identity_key, factors, SESSION_TTL_SECS)
    }

    fn create_with_ttl(
        &self,
        account_id: &str,
        identity_key: &str,
        factors: Vec<Factor>,
        ttl_secs: i64,
    ) -> Option<String> {
        let token = random_b64url(32);
        let mut map = self.sessions.lock().ok()?;
        let now = now_unix();
        map.retain(|_, s| s.expires_at >= now);
        map.insert(
            token.clone(),
            Session {
                account_id: account_id.to_string(),
                identity_key: identity_key.to_string(),
                expires_at: now + ttl_secs,
                factors,
            },
        );
        Some(token)
    }

    /// Resolve a bearer token to its session; expired sessions are
    /// pruned and resolve to `None`.
    pub fn get(&self, token: &str) -> Option<Session> {
        let mut map = self.sessions.lock().ok()?;
        let session = map.get(token).cloned()?;
        if session.expires_at < now_unix() {
            map.remove(token);
            return None;
        }
        Some(session)
    }

    /// End every session acting for `account_id` (#13975: a merged
    /// secondary's sessions end with the merge).
    pub fn revoke_account(&self, account_id: &str) {
        if let Ok(mut map) = self.sessions.lock() {
            map.retain(|_, s| s.account_id != account_id);
        }
    }

    /// End a session (logout / revocation).
    pub fn revoke(&self, token: &str) {
        if let Ok(mut map) = self.sessions.lock() {
            map.remove(token);
        }
    }
}

/// The `Set-Cookie` header value carrying a fresh session token.
/// Host-bound by the browser: Secure, Path=/, and no Domain attribute.
/// Only account-management handlers consume the credential. Existing
/// unprefixed cookies are not accepted; users establish a fresh session.
pub fn session_cookie_header(token: &str) -> String {
    format!(
        "{ACCOUNT_SESSION_COOKIE}={token}; Secure; HttpOnly; Path=/; SameSite=Lax; Max-Age={SESSION_TTL_SECS}"
    )
}

/// Extract the session token from a `Cookie` header value.
pub fn session_token_from_cookie(cookie_header: &str) -> Option<String> {
    for part in cookie_header.split(';') {
        let part = part.trim();
        if let Some(value) = part.strip_prefix(&format!("{ACCOUNT_SESSION_COOKIE}=")) {
            let value = value.trim();
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_round_trip_and_revoke() {
        // Oracle: #16655 acceptance — a session binds the account
        // and the establishing identity until revoked or expired.
        let store = SessionStore::new();
        let token = store.create("drew", "google:sub-1").expect("create");
        let session = store.get(&token).expect("resolves");
        assert_eq!(session.account_id, "drew");
        assert_eq!(session.identity_key, "google:sub-1");
        assert!(session.factors.is_empty());
        store.revoke(&token);
        assert!(store.get(&token).is_none());
    }

    #[test]
    fn revoke_account_ends_only_that_accounts_sessions() {
        let store = SessionStore::new();
        let a1 = store.create("a", "google:a").expect("create");
        let a2 = store.create("a", "github:a").expect("create");
        let b = store.create("b", "google:b").expect("create");
        store.revoke_account("a");
        assert!(store.get(&a1).is_none());
        assert!(store.get(&a2).is_none());
        assert!(store.get(&b).is_some());
    }

    #[test]
    fn expired_session_does_not_resolve() {
        let store = SessionStore::new();
        let token = store
            .create_with_ttl("drew", "google:sub-1", Vec::new(), -1)
            .expect("create");
        assert!(store.get(&token).is_none());
    }

    #[test]
    fn unknown_token_does_not_resolve() {
        let store = SessionStore::new();
        assert!(store.get("no-such-token").is_none());
    }

    #[test]
    fn account_session_cookie_uses_host_prefix_and_bounded_security_attributes() {
        let header = session_cookie_header("tok123");
        let attributes: Vec<_> = header.split(';').map(str::trim).collect();

        // Oracle: RFC 6265bis __Host- cookies require Secure, Path=/,
        // and no Domain attribute; the server-side session TTL bounds Max-Age.
        assert_eq!(attributes[0], "__Host-idp_account_session=tok123");
        assert!(attributes.contains(&"Path=/"));
        assert!(attributes.contains(&"Secure"));
        assert!(attributes.contains(&"HttpOnly"));
        assert!(attributes.contains(&"SameSite=Lax"));
        assert!(attributes.contains(&"Max-Age=600"));
        assert!(
            !attributes
                .iter()
                .any(|attribute| attribute.starts_with("Domain="))
        );
    }

    #[test]
    fn cookie_header_round_trip() {
        let header = session_cookie_header("tok123");
        assert!(header.starts_with("__Host-idp_account_session=tok123;"));
        assert!(header.contains("HttpOnly"));
        let parsed = session_token_from_cookie("other=1; __Host-idp_account_session=tok123; x=2")
            .expect("token parses out of a cookie header");
        assert_eq!(parsed, "tok123");
        assert!(session_token_from_cookie("other=1").is_none());
        assert!(session_token_from_cookie("__Host-idp_account_session=").is_none());
        // Oracle: an old unprefixed cookie cannot supply or override the session.
        assert!(session_token_from_cookie("idp_account_session=legacy").is_none());
        assert_eq!(
            session_token_from_cookie(
                "idp_account_session=legacy; __Host-idp_account_session=tok123"
            ),
            Some("tok123".to_owned())
        );
    }
}
