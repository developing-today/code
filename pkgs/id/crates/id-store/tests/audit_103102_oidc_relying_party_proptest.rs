//! Property-based invariants for `id_store::oidc_relying_party`
//! (audit batch `103102`, 2026-12-28T10:31:02Z).
//!
//! Covers:
//! - `OidcConfig::validate()` acceptance of valid `https://` URLs and loopback `http://`
//!   (`localhost`, `127.0.0.1`, `[::1]`) with optional ports and paths.
//! - Rejection of non-loopback `http://`, userinfo-spoofed loopback (`http://localhost@evil`),
//!   subdomain-spoofed loopback (`http://localhost.evil`), URL fragments (`#...`) on
//!   authorization endpoint or redirect URI, empty `client_id`, and `leeway_secs > MAX_LEEWAY_SECS`.
//! - `MAX_TOKEN_RESPONSE_BYTES` constant sanity.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_core::oidc_login::{IdTokenPolicy, MAX_LEEWAY_SECS};
use id_store::oidc_relying_party::{MAX_TOKEN_RESPONSE_BYTES, OidcConfig};
use proptest::prelude::*;

fn valid_config(host: &str, client_id: &str, leeway_secs: u64) -> OidcConfig {
    OidcConfig {
        authorization_endpoint: format!("https://{host}/authorize"),
        redirect_uri: format!("https://{host}/login/oidc/callback"),
        policy: IdTokenPolicy {
            issuer: format!("https://{host}"),
            client_id: client_id.to_owned(),
            leeway_secs,
        },
    }
}

#[test]
fn max_token_response_bytes_is_64_kib() {
    assert_eq!(MAX_TOKEN_RESPONSE_BYTES, 64 * 1024);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn valid_https_and_loopback_http_configs_pass_validation(
        host in "[a-z][a-z0-9-]{1,12}\\.example",
        client_id in "[a-zA-Z0-9_-]{1,24}",
        leeway_secs in 0_u64..=MAX_LEEWAY_SECS,
        port in 1024_u16..=65535_u16,
        path in "[a-z0-9/_-]{0,16}",
        loopback_kind in 0_u8..3_u8,
    ) {
        let cfg = valid_config(&host, &client_id, leeway_secs);
        prop_assert!(cfg.validate().is_ok());

        let loopback_host = match loopback_kind {
            0 => format!("localhost:{port}"),
            1 => format!("127.0.0.1:{port}"),
            _ => format!("[::1]:{port}"),
        };
        let mut loopback_cfg = cfg;
        loopback_cfg.redirect_uri = format!("http://{loopback_host}/cb/{path}");
        prop_assert!(loopback_cfg.validate().is_ok());
    }

    #[test]
    fn non_loopback_http_and_userinfo_or_subdomain_spoofs_are_rejected(
        evil_host in "[a-z][a-z0-9-]{1,12}\\.evil\\.example",
        client_id in "[a-zA-Z0-9_-]{1,16}",
    ) {
        let mut plain_auth = valid_config("accounts.example", &client_id, 60);
        plain_auth.authorization_endpoint = format!("http://{evil_host}/authorize");
        prop_assert!(plain_auth.validate().is_err());

        let mut plain_issuer = valid_config("accounts.example", &client_id, 60);
        plain_issuer.policy.issuer = format!("http://{evil_host}");
        prop_assert!(plain_issuer.validate().is_err());

        let mut spoof_subdomain = valid_config("accounts.example", &client_id, 60);
        spoof_subdomain.redirect_uri = format!("http://localhost.{evil_host}/cb");
        prop_assert!(spoof_subdomain.validate().is_err());

        let mut spoof_userinfo = valid_config("accounts.example", &client_id, 60);
        spoof_userinfo.redirect_uri = format!("http://localhost@{evil_host}/cb");
        prop_assert!(spoof_userinfo.validate().is_err());
    }

    #[test]
    fn fragments_empty_client_and_excessive_leeway_are_rejected(
        fragment in "[a-zA-Z0-9_-]{0,16}",
        extra_leeway in 1_u64..=10_000_u64,
    ) {
        let mut auth_frag = valid_config("accounts.example", "client-1", 30);
        auth_frag.authorization_endpoint.push('#');
        auth_frag.authorization_endpoint.push_str(&fragment);
        prop_assert!(auth_frag.validate().is_err());

        let mut redir_frag = valid_config("accounts.example", "client-1", 30);
        redir_frag.redirect_uri.push('#');
        redir_frag.redirect_uri.push_str(&fragment);
        prop_assert!(redir_frag.validate().is_err());

        let empty_client = valid_config("accounts.example", "", 30);
        prop_assert!(empty_client.validate().is_err());

        let excess_leeway = valid_config(
            "accounts.example",
            "client-1",
            MAX_LEEWAY_SECS.saturating_add(extra_leeway),
        );
        prop_assert!(excess_leeway.validate().is_err());
    }
}
