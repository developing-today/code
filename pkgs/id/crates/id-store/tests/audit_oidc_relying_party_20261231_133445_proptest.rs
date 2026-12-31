//! Property-based audit tests for `id_store::oidc_relying_party`.
//!
//! Covers `MAX_TOKEN_RESPONSE_BYTES`, `OidcProvider` object-safety and
//! `Send + Sync` bounds, and `OidcConfig::validate` invariants across
//! `https://` URLs, RFC 8252 loopback `http://` hosts (`localhost`,
//! `127.0.0.1`, `[::1]`), non-loopback and userinfo-spoofed `http://`
//! rejections, invalid schemes, fragment rejections on authorization
//! endpoints and redirect URIs, empty `client_id` rejections, and
//! `IdTokenPolicy::leeway_secs` boundary enforcement.

use id_core::oidc_login::{IdTokenPolicy, MAX_LEEWAY_SECS};
use id_store::oidc_relying_party::{MAX_TOKEN_RESPONSE_BYTES, OidcConfig, OidcProvider};
use proptest::prelude::*;

fn base_config() -> OidcConfig {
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

fn host_label() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9]{0,10}"
}

fn url_path() -> impl Strategy<Value = String> {
    "[a-z0-9/_-]{0,24}".prop_map(|segment| format!("/{segment}"))
}

#[test]
fn max_token_response_bytes_is_64_kib() {
    assert_eq!(MAX_TOKEN_RESPONSE_BYTES, 64 * 1024);
}

#[test]
fn oidc_provider_trait_is_object_safe_and_send_sync() {
    fn assert_send_sync<T: Send + Sync + ?Sized>() {}
    assert_send_sync::<dyn OidcProvider>();
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn validate_accepts_valid_https_configs_within_leeway_bounds(
        auth_host in host_label(),
        redir_host in host_label(),
        issuer_host in host_label(),
        auth_path in url_path(),
        redir_path in url_path(),
        client_id in "[a-zA-Z0-9._-]{1,48}",
        leeway_secs in 0u64..=MAX_LEEWAY_SECS,
    ) {
        let cfg = OidcConfig {
            authorization_endpoint: format!("https://{auth_host}.example{auth_path}"),
            redirect_uri: format!("https://{redir_host}.example{redir_path}"),
            policy: IdTokenPolicy {
                issuer: format!("https://{issuer_host}.example"),
                client_id,
                leeway_secs,
            },
        };
        prop_assert!(cfg.validate().is_ok(), "expected valid config: {:?}", cfg);
        prop_assert_eq!(cfg.clone(), cfg);
    }

    #[test]
    fn validate_accepts_rfc8252_loopback_http_hosts(
        loopback_choice in 0u8..3,
        port in proptest::option::of(1u16..=65535),
        path in url_path(),
        field_choice in 0u8..3,
    ) {
        let host = match loopback_choice {
            0 => "localhost",
            1 => "127.0.0.1",
            _ => "[::1]",
        };
        let url = match port {
            Some(p) => format!("http://{host}:{p}{path}"),
            None => format!("http://{host}{path}"),
        };

        let mut cfg = base_config();
        match field_choice {
            0 => cfg.authorization_endpoint = url,
            1 => cfg.redirect_uri = url,
            _ => cfg.policy.issuer = url,
        }
        prop_assert!(cfg.validate().is_ok(), "expected loopback URL to pass: {:?}", cfg);
    }

    #[test]
    fn validate_rejects_non_loopback_and_userinfo_spoofed_http_urls(
        domain in host_label(),
        path in url_path(),
        spoof_choice in 0u8..5,
        field_choice in 0u8..3,
    ) {
        let bad_url = match spoof_choice {
            0 => format!("http://{domain}.example{path}"),
            1 => format!("http://localhost.{domain}.example{path}"),
            2 => format!("http://127.0.0.1.{domain}.example{path}"),
            3 => format!("http://localhost@{domain}.example{path}"),
            _ => format!("http://127.0.0.1@{domain}.example{path}"),
        };

        let mut cfg = base_config();
        match field_choice {
            0 => cfg.authorization_endpoint = bad_url,
            1 => cfg.redirect_uri = bad_url,
            _ => cfg.policy.issuer = bad_url,
        }
        prop_assert!(cfg.validate().is_err(), "expected non-loopback http URL to fail: {:?}", cfg);
    }

    #[test]
    fn validate_rejects_non_http_schemes_and_empty_https(
        scheme_choice in 0u8..6,
        domain in host_label(),
        field_choice in 0u8..3,
    ) {
        let bad_url = match scheme_choice {
            0 => format!("ftp://{domain}.example/auth"),
            1 => format!("javascript:{domain}"),
            2 => format!("file:///{domain}"),
            3 => "https://".to_owned(),
            4 => "http://".to_owned(),
            _ => String::new(),
        };

        let mut cfg = base_config();
        match field_choice {
            0 => cfg.authorization_endpoint = bad_url,
            1 => cfg.redirect_uri = bad_url,
            _ => cfg.policy.issuer = bad_url,
        }
        prop_assert!(cfg.validate().is_err(), "expected invalid scheme to fail: {:?}", cfg);
    }

    #[test]
    fn validate_rejects_fragments_in_authorization_endpoint_and_redirect_uri(
        domain in host_label(),
        path in url_path(),
        fragment in "[a-zA-Z0-9_-]{0,24}",
        use_loopback in any::<bool>(),
        target_redirect in any::<bool>(),
    ) {
        let base = if use_loopback {
            format!("http://127.0.0.1:8080{path}#{fragment}")
        } else {
            format!("https://{domain}.example{path}#{fragment}")
        };

        let mut cfg = base_config();
        if target_redirect {
            cfg.redirect_uri = base;
        } else {
            cfg.authorization_endpoint = base;
        }
        prop_assert!(cfg.validate().is_err(), "expected fragment URL to fail: {:?}", cfg);
    }

    #[test]
    fn validate_rejects_empty_client_id_and_excessive_leeway(
        excess in 1u64..=1_000_000,
    ) {
        let mut empty_client = base_config();
        empty_client.policy.client_id = String::new();
        prop_assert!(empty_client.validate().is_err());

        let mut over_leeway = base_config();
        over_leeway.policy.leeway_secs = MAX_LEEWAY_SECS.saturating_add(excess);
        prop_assert!(over_leeway.validate().is_err());
    }
}
