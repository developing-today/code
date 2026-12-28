//! Property-based tests for `id_store::oidc_relying_party::OidcConfig` validation.
//!
//! Producer audit batch: 2026-12-25T21:51:01Z (Refs #4405, #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::oidc_login::{IdTokenPolicy, MAX_LEEWAY_SECS};
use id_store::oidc_relying_party::{MAX_TOKEN_RESPONSE_BYTES, OidcConfig};
use proptest::prelude::*;

fn host_label() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9]{0,7}".prop_map(|s| s)
}

fn client_id_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_-]{1,24}".prop_map(|s| s)
}

proptest! {
    #[test]
    fn valid_https_and_loopback_configs_pass_validation(
        issuer_host in host_label(),
        auth_host in host_label(),
        loopback in prop_oneof![Just("127.0.0.1"), Just("localhost"), Just("[::1]")],
        port in 1024u16..65535u16,
        client_id in client_id_strategy(),
        leeway_secs in 0u64..=MAX_LEEWAY_SECS,
    ) {
        let cfg = OidcConfig {
            authorization_endpoint: format!("https://{auth_host}.example.com/authorize"),
            redirect_uri: format!("http://{loopback}:{port}/login/oidc/callback"),
            policy: IdTokenPolicy {
                issuer: format!("https://{issuer_host}.example.com"),
                client_id,
                leeway_secs,
            },
        };
        prop_assert!(cfg.validate().is_ok());
    }

    #[test]
    fn empty_client_id_or_excessive_leeway_is_rejected(
        host in host_label(),
        extra_leeway in 1u64..=10_000u64,
    ) {
        let empty_client = OidcConfig {
            authorization_endpoint: format!("https://{host}.example.com/authorize"),
            redirect_uri: format!("https://{host}.example.com/callback"),
            policy: IdTokenPolicy {
                issuer: format!("https://{host}.example.com"),
                client_id: String::new(),
                leeway_secs: 0,
            },
        };
        prop_assert!(empty_client.validate().is_err());

        let huge_leeway = OidcConfig {
            authorization_endpoint: format!("https://{host}.example.com/authorize"),
            redirect_uri: format!("https://{host}.example.com/callback"),
            policy: IdTokenPolicy {
                issuer: format!("https://{host}.example.com"),
                client_id: "client-1".to_owned(),
                leeway_secs: MAX_LEEWAY_SECS.saturating_add(extra_leeway),
            },
        };
        prop_assert!(huge_leeway.validate().is_err());
    }

    #[test]
    fn non_loopback_http_and_other_schemes_rejected_in_every_url_field(
        scheme in prop_oneof![Just("http"), Just("ftp"), Just("ws"), Just("file")],
        host in host_label(),
        field_idx in 0u8..3u8,
    ) {
        let bad_url = format!("{scheme}://{host}.example.com/endpoint");
        let good_url = format!("https://{host}.example.com/ok");
        let mut cfg = OidcConfig {
            authorization_endpoint: good_url.clone(),
            redirect_uri: good_url.clone(),
            policy: IdTokenPolicy {
                issuer: good_url,
                client_id: "client-1".to_owned(),
                leeway_secs: 30,
            },
        };
        match field_idx {
            0 => cfg.authorization_endpoint = bad_url,
            1 => cfg.redirect_uri = bad_url,
            _ => cfg.policy.issuer = bad_url,
        }
        prop_assert!(cfg.validate().is_err());
    }

    #[test]
    fn fragments_in_authorization_endpoint_or_redirect_uri_are_rejected(
        host in host_label(),
        frag in "[a-z0-9_-]{1,12}",
        in_redirect in any::<bool>(),
    ) {
        let mut cfg = OidcConfig {
            authorization_endpoint: format!("https://{host}.example.com/authorize"),
            redirect_uri: format!("https://{host}.example.com/callback"),
            policy: IdTokenPolicy {
                issuer: format!("https://{host}.example.com"),
                client_id: "client-1".to_owned(),
                leeway_secs: 60,
            },
        };
        if in_redirect {
            cfg.redirect_uri.push('#');
            cfg.redirect_uri.push_str(&frag);
        } else {
            cfg.authorization_endpoint.push('#');
            cfg.authorization_endpoint.push_str(&frag);
        }
        let err = cfg.validate().unwrap_err();
        prop_assert!(err.to_string().contains("fragment"));
    }
}

#[test]
fn max_token_response_bytes_is_positive_64_kib() {
    assert_eq!(MAX_TOKEN_RESPONSE_BYTES, 64 * 1024);
}
