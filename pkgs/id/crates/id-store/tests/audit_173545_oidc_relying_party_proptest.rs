//! Property-based audit tests for `id_store::oidc_relying_party` (run 173545).
//!
//! Audits `pkgs/id/crates/id-store/src/oidc_relying_party.rs` (Rank #5, seed `22ba9b4707`):
//! - `OidcConfig::validate` acceptance of valid `https://` and RFC 8252 loopback `http://` URLs
//! - Rejection of empty `client_id` and `leeway_secs > MAX_LEEWAY_SECS`
//! - Rejection of non-loopback `http://` and non-HTTP schemes across all three URL fields
//! - Rejection of `#` fragments in `authorization_endpoint` and `redirect_uri`
//! - Stability of `MAX_TOKEN_RESPONSE_BYTES`
//!
//! Refs #4405, #20785, #13710, #5885

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_core::oidc_login::{IdTokenPolicy, MAX_LEEWAY_SECS};
use id_store::oidc_relying_party::{MAX_TOKEN_RESPONSE_BYTES, OidcConfig};
use proptest::prelude::*;

fn valid_url_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        "[a-z0-9-]{1,16}".prop_map(|host| format!("https://{host}.example/oauth")),
        (1u16..65535u16).prop_map(|port| format!("http://localhost:{port}/callback")),
        (1u16..65535u16).prop_map(|port| format!("http://127.0.0.1:{port}/callback")),
        (1u16..65535u16).prop_map(|port| format!("http://[::1]:{port}/callback")),
        Just("http://localhost/callback".to_owned()),
        Just("http://127.0.0.1/callback".to_owned()),
        Just("http://[::1]/callback".to_owned()),
    ]
}

fn insecure_url_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        "[a-z0-9]{1,12}".prop_map(|host| format!("http://{host}.example/path")),
        Just("http://127.0.0.2:8080/callback".to_owned()),
        Just("http://localhost.evil.example/callback".to_owned()),
        Just("ftp://accounts.example/authorize".to_owned()),
        Just("javascript:alert(1)".to_owned()),
        Just("https://".to_owned()),
        Just(String::new()),
    ]
}

fn valid_config(
    auth: String,
    redirect: String,
    issuer: String,
    client_id: String,
    leeway: u64,
) -> OidcConfig {
    OidcConfig {
        authorization_endpoint: auth,
        redirect_uri: redirect,
        policy: IdTokenPolicy {
            issuer,
            client_id,
            leeway_secs: leeway,
        },
    }
}

#[test]
fn max_token_response_bytes_is_64_kib() {
    assert_eq!(MAX_TOKEN_RESPONSE_BYTES, 64 * 1024);
}

proptest! {
    #[test]
    fn valid_https_and_loopback_http_configs_pass_validation(
        auth in valid_url_strategy(),
        redirect in valid_url_strategy(),
        issuer in valid_url_strategy(),
        client_id in "[a-zA-Z0-9._-]{1,32}",
        leeway in 0u64..=MAX_LEEWAY_SECS,
    ) {
        let cfg = valid_config(auth, redirect, issuer, client_id, leeway);
        prop_assert!(cfg.validate().is_ok());
    }

    #[test]
    fn empty_client_id_and_excess_leeway_are_rejected(
        auth in valid_url_strategy(),
        redirect in valid_url_strategy(),
        issuer in valid_url_strategy(),
        extra_leeway in 1u64..10_000u64,
    ) {
        let empty_client = valid_config(
            auth.clone(),
            redirect.clone(),
            issuer.clone(),
            String::new(),
            0,
        );
        prop_assert!(empty_client.validate().is_err());

        let high_leeway = valid_config(
            auth,
            redirect,
            issuer,
            "client-1".to_owned(),
            MAX_LEEWAY_SECS.saturating_add(extra_leeway),
        );
        prop_assert!(high_leeway.validate().is_err());
    }

    #[test]
    fn insecure_urls_are_rejected_in_every_config_field(
        bad_url in insecure_url_strategy(),
        good_a in valid_url_strategy(),
        good_b in valid_url_strategy(),
        client_id in "[a-z0-9]{1,16}",
    ) {
        let bad_auth = valid_config(bad_url.clone(), good_a.clone(), good_b.clone(), client_id.clone(), 0);
        prop_assert!(bad_auth.validate().is_err());

        let bad_redirect = valid_config(good_a.clone(), bad_url.clone(), good_b.clone(), client_id.clone(), 0);
        prop_assert!(bad_redirect.validate().is_err());

        let bad_issuer = valid_config(good_a, good_b, bad_url, client_id, 0);
        prop_assert!(bad_issuer.validate().is_err());
    }

    #[test]
    fn fragments_in_authorization_endpoint_or_redirect_uri_are_rejected(
        auth in valid_url_strategy(),
        redirect in valid_url_strategy(),
        issuer in valid_url_strategy(),
        frag in "[a-z0-9_-]{0,16}",
    ) {
        let bad_auth = valid_config(
            format!("{auth}#{frag}"),
            redirect.clone(),
            issuer.clone(),
            "client-1".to_owned(),
            0,
        );
        prop_assert!(bad_auth.validate().is_err());

        let bad_redirect = valid_config(
            auth,
            format!("{redirect}#{frag}"),
            issuer,
            "client-1".to_owned(),
            0,
        );
        prop_assert!(bad_redirect.validate().is_err());
    }
}
