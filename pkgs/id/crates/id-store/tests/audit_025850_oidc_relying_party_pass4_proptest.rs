//! Pass-4 property-based audit tests for `id_store::oidc_relying_party`.
//!
//! Refs #13710, #23865, #5885.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use anyhow::Result;
use id_core::oidc_login::{IdTokenPolicy, MAX_LEEWAY_SECS};
use id_store::oidc_relying_party::{MAX_TOKEN_RESPONSE_BYTES, OidcConfig, OidcProvider};
use proptest::prelude::*;

struct StubProvider;

impl OidcProvider for StubProvider {
    fn exchange_code(&self, _body: &str) -> Result<String> {
        Ok("{}".to_owned())
    }

    fn jwks(&self) -> Result<String> {
        Ok(r#"{"keys":[]}"#.to_owned())
    }
}

fn valid_label() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{0,12}".prop_filter("non-loopback label", |s| s != "localhost")
}

fn valid_path_segment() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._-]{1,16}"
}

fn valid_client_id() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._-]{1,32}"
}

fn base_https_config(host: &str, path: &str, client_id: &str, leeway_secs: u64) -> OidcConfig {
    OidcConfig {
        authorization_endpoint: format!("https://{host}.example/{path}/authorize"),
        redirect_uri: format!("https://{host}.example/{path}/callback"),
        policy: IdTokenPolicy {
            issuer: format!("https://{host}.example"),
            client_id: client_id.to_owned(),
            leeway_secs,
        },
    }
}

#[test]
fn token_response_cap_and_provider_trait_bounds_hold() {
    assert_eq!(MAX_TOKEN_RESPONSE_BYTES, 64 * 1024);
    let provider: Box<dyn OidcProvider> = Box::new(StubProvider);
    assert!(
        provider
            .exchange_code("grant_type=authorization_code")
            .is_ok()
    );
    assert!(provider.jwks().is_ok());
}

proptest! {
    #[test]
    fn valid_https_configs_within_leeway_always_validate(
        host in valid_label(),
        path in valid_path_segment(),
        client_id in valid_client_id(),
        leeway_secs in 0u64..=MAX_LEEWAY_SECS,
    ) {
        let cfg = base_https_config(&host, &path, &client_id, leeway_secs);
        prop_assert!(cfg.validate().is_ok());
        prop_assert_eq!(cfg.clone(), cfg.clone());
        prop_assert!(!format!("{:?}", cfg).is_empty(), "assertion failed");
    }

    #[test]
    fn empty_client_id_is_always_rejected(
        host in valid_label(),
        path in valid_path_segment(),
        leeway_secs in 0u64..=MAX_LEEWAY_SECS,
    ) {
        let cfg = base_https_config(&host, &path, "", leeway_secs);
        prop_assert!(cfg.validate().is_err());
    }

    #[test]
    fn leeway_above_ceiling_is_always_rejected(
        host in valid_label(),
        path in valid_path_segment(),
        client_id in valid_client_id(),
        excess in 1u64..=1_000_000u64,
    ) {
        let leeway = MAX_LEEWAY_SECS.saturating_add(excess);
        let cfg = base_https_config(&host, &path, &client_id, leeway);
        prop_assert!(cfg.validate().is_err());
    }

    #[test]
    fn loopback_http_urls_are_accepted(
        loopback in prop_oneof![Just("localhost"), Just("127.0.0.1"), Just("[::1]")],
        port in prop::option::of(1024u16..=65535u16),
        path in valid_path_segment(),
        client_id in valid_client_id(),
    ) {
        let authority = match port {
            Some(p) => format!("{loopback}:{p}"),
            None => loopback.to_owned(),
        };
        let cfg = OidcConfig {
            authorization_endpoint: format!("http://{authority}/{path}/authorize"),
            redirect_uri: format!("http://{authority}/{path}/callback"),
            policy: IdTokenPolicy {
                issuer: format!("http://{authority}"),
                client_id,
                leeway_secs: 30,
            },
        };
        prop_assert!(cfg.validate().is_ok());
    }

    #[test]
    fn non_loopback_plain_http_is_rejected_for_every_url_field(
        host in valid_label(),
        path in valid_path_segment(),
        client_id in valid_client_id(),
        which in 0u8..3u8,
    ) {
        let mut cfg = base_https_config(&host, &path, &client_id, 30);
        let insecure = format!("http://{host}.example/{path}");
        match which {
            0 => cfg.authorization_endpoint = insecure,
            1 => cfg.redirect_uri = insecure,
            _ => cfg.policy.issuer = insecure,
        }
        prop_assert!(cfg.validate().is_err());
    }

    #[test]
    fn fragments_in_auth_endpoint_or_redirect_uri_are_rejected(
        host in valid_label(),
        path in valid_path_segment(),
        frag in valid_path_segment(),
        client_id in valid_client_id(),
        in_redirect in any::<bool>(),
    ) {
        let mut cfg = base_https_config(&host, &path, &client_id, 30);
        if in_redirect {
            cfg.redirect_uri = format!("{}#{frag}", cfg.redirect_uri);
        } else {
            cfg.authorization_endpoint = format!("{}#{frag}", cfg.authorization_endpoint);
        }
        prop_assert!(cfg.validate().is_err());
    }
}
