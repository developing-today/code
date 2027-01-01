//! Property-based tests for `id_store::oidc_relying_party::OidcConfig`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::oidc_login::{IdTokenPolicy, MAX_LEEWAY_SECS};
use id_store::oidc_relying_party::{MAX_TOKEN_RESPONSE_BYTES, OidcConfig};
use proptest::prelude::*;

fn host_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{0,12}\\.[a-z]{2,6}".prop_map(String::from)
}

fn path_strategy() -> impl Strategy<Value = String> {
    "/[a-z0-9/_-]{0,24}".prop_map(String::from)
}

fn client_id_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._-]{1,32}".prop_map(String::from)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn https_configs_without_fragments_validate(
        host in host_strategy(),
        auth_path in path_strategy(),
        cb_path in path_strategy(),
        client_id in client_id_strategy(),
        leeway_secs in 0u64..=3600u64,
    ) {
        let mut cfg = OidcConfig {
            authorization_endpoint: format!("https://{host}{auth_path}"),
            redirect_uri: format!("https://{host}{cb_path}"),
            policy: IdTokenPolicy {
                issuer: format!("https://{host}"),
                client_id,
                leeway_secs,
            },
        };
        prop_assert_eq!(cfg.validate().is_ok(), leeway_secs <= MAX_LEEWAY_SECS);
        cfg.policy.leeway_secs = MAX_LEEWAY_SECS;
        prop_assert!(cfg.validate().is_ok());
        cfg.policy.leeway_secs += 1;
        let error = cfg.validate().expect_err("above maximum clock leeway");
        prop_assert!(error.to_string().contains("OIDC clock leeway"));
    }

    #[test]
    fn loopback_http_configs_validate(
        loopback in prop_oneof![Just("localhost"), Just("127.0.0.1"), Just("[::1]")],
        port in 1024u16..=65535u16,
        path in path_strategy(),
        client_id in client_id_strategy(),
    ) {
        let cfg = OidcConfig {
            authorization_endpoint: format!("http://{loopback}:{port}/authorize"),
            redirect_uri: format!("http://{loopback}:{port}{path}"),
            policy: IdTokenPolicy {
                issuer: format!("http://{loopback}:{port}"),
                client_id,
                leeway_secs: 30,
            },
        };
        prop_assert!(cfg.validate().is_ok());
    }

    #[test]
    fn non_loopback_http_and_fragments_and_empty_client_are_rejected(
        host in host_strategy(),
        fragment in "[a-z0-9]{1,12}",
        client_id in client_id_strategy(),
    ) {
        // Non-loopback plain HTTP issuer must be rejected.
        let insecure_issuer = OidcConfig {
            authorization_endpoint: format!("https://{host}/authorize"),
            redirect_uri: format!("https://{host}/cb"),
            policy: IdTokenPolicy {
                issuer: format!("http://{host}"),
                client_id: client_id.clone(),
                leeway_secs: 60,
            },
        };
        prop_assert!(insecure_issuer.validate().is_err());

        // Fragment in authorization_endpoint must be rejected.
        let auth_frag = OidcConfig {
            authorization_endpoint: format!("https://{host}/authorize#{fragment}"),
            redirect_uri: format!("https://{host}/cb"),
            policy: IdTokenPolicy {
                issuer: format!("https://{host}"),
                client_id: client_id.clone(),
                leeway_secs: 60,
            },
        };
        prop_assert!(auth_frag.validate().is_err());

        // Fragment in redirect_uri must be rejected.
        let redir_frag = OidcConfig {
            authorization_endpoint: format!("https://{host}/authorize"),
            redirect_uri: format!("https://{host}/cb#{fragment}"),
            policy: IdTokenPolicy {
                issuer: format!("https://{host}"),
                client_id,
                leeway_secs: 60,
            },
        };
        prop_assert!(redir_frag.validate().is_err());

        // Empty client_id must be rejected.
        let empty_client = OidcConfig {
            authorization_endpoint: format!("https://{host}/authorize"),
            redirect_uri: format!("https://{host}/cb"),
            policy: IdTokenPolicy {
                issuer: format!("https://{host}"),
                client_id: String::new(),
                leeway_secs: 60,
            },
        };
        prop_assert!(empty_client.validate().is_err());
    }

    #[test]
    fn arbitrary_non_http_schemes_fail_closed(
        scheme in prop_oneof![Just("ftp"), Just("file"), Just("javascript"), Just("data")],
        host in host_strategy(),
    ) {
        let cfg = OidcConfig {
            authorization_endpoint: format!("{scheme}://{host}/authorize"),
            redirect_uri: format!("https://{host}/cb"),
            policy: IdTokenPolicy {
                issuer: format!("https://{host}"),
                client_id: "client".to_owned(),
                leeway_secs: 60,
            },
        };
        prop_assert!(cfg.validate().is_err());
        prop_assert!(MAX_TOKEN_RESPONSE_BYTES >= 1024);
    }
}
