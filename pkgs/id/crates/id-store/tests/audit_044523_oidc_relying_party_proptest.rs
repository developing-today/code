//! Property-based tests for `oidc_relying_party` configuration validation and
//! relying-party login boundary invariants (Refs #13710, #5885, #4405, #20785).
//!
//! Validates:
//! - `OidcConfig::validate` acceptance of `https://` URLs and loopback `http://`
//!   (`localhost`, `127.0.0.1`, `[::1]`) with non-empty `client_id` and
//!   `leeway_secs <= MAX_LEEWAY_SECS`.
//! - Fail-closed rejection of non-loopback `http://`, non-HTTP schemes, empty
//!   `client_id`, `leeway_secs > MAX_LEEWAY_SECS`, and `#fragment` in
//!   `authorization_endpoint` or `redirect_uri`.
//! - `LoginAuthorizer::with_oidc` OIDC start/finish state-machine invariants:
//!   unique `state` per start, PKCE `code_challenge` present without leaking
//!   `code_verifier`, empty-code and unknown-state rejection, and single-use
//!   state consumption without calling `OidcProvider` for guessed states.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use anyhow::Result;
use id_core::oidc_login::{IdTokenPolicy, MAX_LEEWAY_SECS};
use id_store::login_authorizer::{LoginAuthorizer, LoginRequest, LoginResponse};
use id_store::login_binding::LoginBindingStore;
use id_store::oidc_relying_party::{MAX_TOKEN_RESPONSE_BYTES, OidcConfig, OidcProvider};
use proptest::prelude::*;

fn host_label() -> BoxedStrategy<String> {
    proptest::string::string_regex("[a-z][a-z0-9-]{1,14}")
        .map(Strategy::boxed)
        .unwrap_or_else(|_| Just("example".to_owned()).boxed())
}

fn path_segment() -> BoxedStrategy<String> {
    proptest::string::string_regex("[a-zA-Z0-9._-]{1,16}")
        .map(Strategy::boxed)
        .unwrap_or_else(|_| Just("cb".to_owned()).boxed())
}

fn valid_https_config(host: &str, path: &str, client_id: &str, leeway_secs: u64) -> OidcConfig {
    OidcConfig {
        authorization_endpoint: format!("https://{host}.example/{path}/authorize"),
        redirect_uri: format!("https://app.{host}.example/{path}/callback"),
        policy: IdTokenPolicy {
            issuer: format!("https://{host}.example"),
            client_id: client_id.to_owned(),
            leeway_secs,
        },
    }
}

struct CountingRejectProvider {
    exchange_calls: Arc<AtomicUsize>,
    jwks_calls: Arc<AtomicUsize>,
    oversized: bool,
}

impl OidcProvider for CountingRejectProvider {
    fn exchange_code(&self, _body: &str) -> Result<String> {
        self.exchange_calls.fetch_add(1, Ordering::SeqCst);
        if self.oversized {
            Ok("x".repeat(MAX_TOKEN_RESPONSE_BYTES + 1))
        } else {
            Ok(r#"{"error":"invalid_grant"}"#.to_owned())
        }
    }

    fn jwks(&self) -> Result<String> {
        self.jwks_calls.fetch_add(1, Ordering::SeqCst);
        Ok(r#"{"keys":[]}"#.to_owned())
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `OidcConfig::validate` must accept valid HTTPS configs and loopback HTTP
    /// redirect URIs, and reject empty `client_id`, excessive leeway,
    /// non-loopback HTTP, and `#fragment` suffixes.
    #[test]
    fn prop_oidc_config_validation_boundaries(
        host in host_label(),
        path in path_segment(),
        client_id in path_segment(),
        leeway_ok in 0u64..=MAX_LEEWAY_SECS,
        extra_leeway in 1u64..=10_000u64,
        port in 1024u16..=65000u16,
        frag in path_segment(),
    ) {
        let cfg = valid_https_config(&host, &path, &client_id, leeway_ok);
        prop_assert!(cfg.validate().is_ok());

        // Loopback HTTP redirect URIs are permitted by RFC 8252.
        for loopback in [
            format!("http://localhost:{port}/{path}"),
            format!("http://127.0.0.1:{port}/{path}"),
            format!("http://[::1]:{port}/{path}"),
        ] {
            let mut lb = cfg.clone();
            lb.redirect_uri = loopback;
            prop_assert!(lb.validate().is_ok());
        }

        // Empty client_id must be rejected.
        let mut empty_client = cfg.clone();
        empty_client.policy.client_id.clear();
        prop_assert!(empty_client.validate().is_err());

        // Leeway above MAX_LEEWAY_SECS must be rejected.
        let mut high_leeway = cfg.clone();
        high_leeway.policy.leeway_secs = MAX_LEEWAY_SECS.saturating_add(extra_leeway);
        prop_assert!(high_leeway.validate().is_err());

        // Non-loopback plain HTTP must be rejected across all three URLs.
        let mut plain_auth = cfg.clone();
        plain_auth.authorization_endpoint = format!("http://{host}.example/authorize");
        prop_assert!(plain_auth.validate().is_err());

        let mut plain_redir = cfg.clone();
        plain_redir.redirect_uri = format!("http://{host}.example/callback");
        prop_assert!(plain_redir.validate().is_err());

        let mut plain_iss = cfg.clone();
        plain_iss.policy.issuer = format!("http://{host}.example");
        prop_assert!(plain_iss.validate().is_err());

        // Fragments in authorization_endpoint or redirect_uri must be rejected.
        let mut frag_auth = cfg.clone();
        frag_auth.authorization_endpoint = format!("{}#{frag}", cfg.authorization_endpoint);
        prop_assert!(frag_auth.validate().is_err());

        let mut frag_redir = cfg;
        frag_redir.redirect_uri = format!("{}#{frag}", frag_redir.redirect_uri);
        prop_assert!(frag_redir.validate().is_err());
    }

    /// `LoginAuthorizer::with_oidc` must issue unique PKCE states without
    /// leaking `code_verifier`, reject guessed states before contacting
    /// `OidcProvider`, reject empty codes, and fail closed on oversized or
    /// error token responses while consuming the pending state once.
    #[test]
    fn prop_oidc_authorizer_state_single_use_and_provider_guards(
        host in host_label(),
        guessed_state in path_segment(),
        code in path_segment(),
        oversized in any::<bool>(),
        now in 1_700_000_000u64..=1_800_000_000u64,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let store = LoginBindingStore::new(Arc::new(
            redb::Database::create(dir.path().join("bindings.redb")).unwrap(),
        ))
        .unwrap();
        let exchange_calls = Arc::new(AtomicUsize::new(0));
        let jwks_calls = Arc::new(AtomicUsize::new(0));
        let provider = CountingRejectProvider {
            exchange_calls: Arc::clone(&exchange_calls),
            jwks_calls: Arc::clone(&jwks_calls),
            oversized,
        };
        let cfg = valid_https_config(&host, "oidc", "client-1", 60);
        let auth = LoginAuthorizer::new(store, "https://id.example", 300)
            .unwrap()
            .with_oidc(cfg, Box::new(provider))
            .unwrap();

        let LoginResponse::OidcLoginStarted {
            authorization_url: url1,
            state: state1,
        } = auth.dispatch(LoginRequest::OidcLoginStart, now).unwrap()
        else {
            panic!("expected OidcLoginStarted");
        };
        let LoginResponse::OidcLoginStarted {
            authorization_url: url2,
            state: state2,
        } = auth.dispatch(LoginRequest::OidcLoginStart, now).unwrap()
        else {
            panic!("expected OidcLoginStarted");
        };

        prop_assert_ne!(&state1, &state2);
        prop_assert!(url1.contains("code_challenge="));
        prop_assert!(!url1.contains("code_verifier"));
        let state1_q = format!("state={}", state1);
        prop_assert!(url1.contains(&state1_q));
        let state2_q = format!("state={}", state2);
        prop_assert!(url2.contains(&state2_q));

        // Guessed state must be refused before any network call to OidcProvider.
        let bad_state = format!("guessed-{guessed_state}");
        prop_assert!(auth
            .dispatch(
                LoginRequest::OidcLoginFinish {
                    state: bad_state,
                    code: code.clone(),
                },
                now + 1,
            )
            .is_err(), "expected dispatch rejection");
        prop_assert_eq!(exchange_calls.load(Ordering::SeqCst), 0);

        // Empty code must fail without contacting OidcProvider.
        prop_assert!(auth
            .dispatch(
                LoginRequest::OidcLoginFinish {
                    state: state1.clone(),
                    code: String::new(),
                },
                now + 1,
            )
            .is_err(), "expected dispatch rejection");
        prop_assert_eq!(exchange_calls.load(Ordering::SeqCst), 0);

        // Valid state with provider error / oversized body must fail closed and
        // consume the single-use state so replay does not hit the provider again.
        prop_assert!(auth
            .dispatch(
                LoginRequest::OidcLoginFinish {
                    state: state2.clone(),
                    code: code.clone(),
                },
                now + 1,
            )
            .is_err(), "expected dispatch rejection");
        prop_assert_eq!(exchange_calls.load(Ordering::SeqCst), 1);
        prop_assert_eq!(jwks_calls.load(Ordering::SeqCst), 0);

        // Replay of state2 must be refused before contacting provider.
        prop_assert!(auth
            .dispatch(
                LoginRequest::OidcLoginFinish {
                    state: state2,
                    code,
                },
                now + 2,
            )
            .is_err(), "expected dispatch rejection");
        prop_assert_eq!(exchange_calls.load(Ordering::SeqCst), 1);
    }
}
