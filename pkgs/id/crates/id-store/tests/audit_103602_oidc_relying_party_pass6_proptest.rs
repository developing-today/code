//! Pass 6 property-based tests for `id_store::oidc_relying_party`
//! (Refs #13710, Refs #5885, Refs #23865, Refs #4405).
//!
//! Validates `OidcConfig::validate` URL scheme and loopback rules, fragment
//! rejection on authorization endpoint and redirect URI, empty client ID
//! rejection, and `MAX_LEEWAY_SECS` boundary enforcement.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::oidc_login::{IdTokenPolicy, MAX_LEEWAY_SECS};
use id_store::oidc_relying_party::{MAX_TOKEN_RESPONSE_BYTES, OidcConfig};
use proptest::prelude::*;

fn base_config(client_id: String, leeway_secs: u64) -> OidcConfig {
    OidcConfig {
        authorization_endpoint: "https://accounts.example/authorize".to_owned(),
        redirect_uri: "https://id.example/login/oidc/callback".to_owned(),
        policy: IdTokenPolicy {
            issuer: "https://accounts.example".to_owned(),
            client_id,
            leeway_secs,
        },
    }
}

proptest! {
    #[test]
    fn https_config_enforces_client_id_and_leeway_bounds(
        client_id in "[a-zA-Z0-9_-]{1,24}",
        leeway_secs in 0_u64..=(MAX_LEEWAY_SECS.saturating_add(120)),
    ) {
        prop_assert_eq!(MAX_TOKEN_RESPONSE_BYTES, 64 * 1024);

        let cfg = base_config(client_id, leeway_secs);
        if leeway_secs <= MAX_LEEWAY_SECS {
            prop_assert!(cfg.validate().is_ok());
        } else {
            prop_assert!(cfg.validate().is_err());
        }

        let empty_client = base_config(String::new(), 0);
        prop_assert!(empty_client.validate().is_err());
    }

    #[test]
    fn fragments_in_auth_endpoint_or_redirect_uri_are_rejected(
        frag in "[a-zA-Z0-9_-]{0,16}",
    ) {
        let mut bad_auth = base_config("client-a".to_owned(), 30);
        bad_auth.authorization_endpoint = format!("https://accounts.example/authorize#{frag}");
        prop_assert!(bad_auth.validate().is_err());

        let mut bad_redir = base_config("client-a".to_owned(), 30);
        bad_redir.redirect_uri = format!("https://id.example/callback#{frag}");
        prop_assert!(bad_redir.validate().is_err());
    }

    #[test]
    fn http_loopback_hosts_accepted_and_spoofed_or_remote_hosts_rejected(
        port in 1024_u16..65000,
        host_label in "[a-z]{3,10}",
    ) {
        for loopback in [
            format!("http://localhost:{port}/callback"),
            format!("http://127.0.0.1:{port}/callback"),
            format!("http://[::1]:{port}/callback"),
        ] {
            let mut cfg = base_config("client-a".to_owned(), 30);
            cfg.redirect_uri = loopback;
            prop_assert!(cfg.validate().is_ok());
        }

        for remote in [
            format!("http://{host_label}.example/callback"),
            format!("http://localhost.{host_label}.example/callback"),
            format!("http://localhost@{host_label}.example/callback"),
            format!("http://127.0.0.1.{host_label}.example/callback"),
        ] {
            let mut cfg = base_config("client-a".to_owned(), 30);
            cfg.redirect_uri = remote;
            prop_assert!(cfg.validate().is_err());
        }
    }

    #[test]
    fn non_http_schemes_and_empty_https_remainder_are_rejected(
        path in "[a-z0-9/]{1,20}",
    ) {
        for bad_url in [
            "https://".to_owned(),
            "http://".to_owned(),
            format!("ftp://accounts.example/{path}"),
            format!("javascript:{path}"),
            format!("accounts.example/{path}"),
        ] {
            let mut a = base_config("client-a".to_owned(), 30);
            a.authorization_endpoint = bad_url.clone();
            prop_assert!(a.validate().is_err());

            let mut b = base_config("client-a".to_owned(), 30);
            b.redirect_uri = bad_url.clone();
            prop_assert!(b.validate().is_err());

            let mut c = base_config("client-a".to_owned(), 30);
            c.policy.issuer = bad_url;
            prop_assert!(c.validate().is_err());
        }
    }
}
