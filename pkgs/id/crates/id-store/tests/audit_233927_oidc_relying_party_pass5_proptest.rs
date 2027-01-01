//! Pass-5 Batch 22 (`233927`) property-based tests for `id_store::oidc_relying_party` (`Refs #13710`).
//!
//! Producer-complete and statically audited (`compiled_by_producer: false`).

use id_core::oidc_login::{IdTokenPolicy, MAX_LEEWAY_SECS};
use id_store::oidc_relying_party::{MAX_TOKEN_RESPONSE_BYTES, OidcConfig};
use proptest::prelude::*;

fn proptest_cfg(default_cases: u32) -> ProptestConfig {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|raw| raw.parse::<u32>().ok())
        .filter(|&count| count > 0)
        .unwrap_or(default_cases);
    ProptestConfig::with_cases(cases)
}

fn arb_host() -> impl Strategy<Value = String> {
    "[a-z]{2,12}\\.[a-z]{2,6}"
}

fn arb_path() -> impl Strategy<Value = String> {
    "/[a-z0-9/_-]{1,24}"
}

fn arb_loopback_http() -> impl Strategy<Value = String> {
    (
        prop_oneof![
            Just("localhost".to_owned()),
            Just("127.0.0.1".to_owned()),
            Just("[::1]".to_owned()),
        ],
        proptest::option::of(1024u16..=65000),
        arb_path(),
    )
        .prop_map(|(host, port, path)| match port {
            Some(p) => format!("http://{host}:{p}{path}"),
            None => format!("http://{host}{path}"),
        })
}

proptest! {
    #![proptest_config(proptest_cfg(64))]

    #[test]
    fn prop_oidc_config_accepts_https_and_loopback_http(
        auth_host in arb_host(),
        auth_path in arb_path(),
        issuer_host in arb_host(),
        redirect_loopback in arb_loopback_http(),
        client_id in "[a-zA-Z0-9._-]{1,32}",
        leeway_secs in 0u64..=MAX_LEEWAY_SECS,
    ) {
        prop_assert_eq!(MAX_TOKEN_RESPONSE_BYTES, 64 * 1024);

        let cfg_https = OidcConfig {
            authorization_endpoint: format!("https://{auth_host}{auth_path}"),
            redirect_uri: format!("https://{auth_host}/callback"),
            policy: IdTokenPolicy {
                issuer: format!("https://{issuer_host}"),
                client_id: client_id.clone(),
                leeway_secs,
            },
        };
        prop_assert!(cfg_https.validate().is_ok());
        prop_assert_eq!(cfg_https.clone(), cfg_https);

        let cfg_loopback = OidcConfig {
            authorization_endpoint: format!("https://{auth_host}{auth_path}"),
            redirect_uri: redirect_loopback,
            policy: IdTokenPolicy {
                issuer: format!("https://{issuer_host}"),
                client_id,
                leeway_secs,
            },
        };
        prop_assert!(cfg_loopback.validate().is_ok());
    }

    #[test]
    fn prop_oidc_config_rejects_non_loopback_http_and_host_confusion(
        remote_host in arb_host(),
        path in arb_path(),
        client_id in "[a-zA-Z0-9._-]{1,24}",
        leeway_secs in 0u64..=MAX_LEEWAY_SECS,
    ) {
        let base = OidcConfig {
            authorization_endpoint: "https://accounts.example/authorize".to_owned(),
            redirect_uri: "https://id.example/callback".to_owned(),
            policy: IdTokenPolicy {
                issuer: "https://accounts.example".to_owned(),
                client_id,
                leeway_secs,
            },
        };

        // Plain http on non-loopback host is rejected in all three URL fields.
        let mut bad_auth = base.clone();
        bad_auth.authorization_endpoint = format!("http://{remote_host}{path}");
        prop_assert!(bad_auth.validate().is_err());

        let mut bad_redirect = base.clone();
        bad_redirect.redirect_uri = format!("http://{remote_host}{path}");
        prop_assert!(bad_redirect.validate().is_err());

        let mut bad_issuer = base.clone();
        bad_issuer.policy.issuer = format!("http://{remote_host}");
        prop_assert!(bad_issuer.validate().is_err());

        // Host-confusion attacks: localhost prefix or userinfo@remote_host.
        let mut prefix_spoof = base.clone();
        prefix_spoof.redirect_uri = format!("http://localhost.{remote_host}{path}");
        prop_assert!(prefix_spoof.validate().is_err());

        let mut userinfo_spoof = base;
        userinfo_spoof.redirect_uri = format!("http://localhost@{remote_host}{path}");
        prop_assert!(userinfo_spoof.validate().is_err());
    }

    #[test]
    fn prop_oidc_config_rejects_fragments_empty_client_and_excess_leeway(
        auth_host in arb_host(),
        frag in "[a-z0-9_-]{1,16}",
        extra_leeway in 1u64..=3600,
    ) {
        let base = OidcConfig {
            authorization_endpoint: format!("https://{auth_host}/authorize"),
            redirect_uri: format!("https://{auth_host}/callback"),
            policy: IdTokenPolicy {
                issuer: format!("https://{auth_host}"),
                client_id: "id-client".to_owned(),
                leeway_secs: MAX_LEEWAY_SECS,
            },
        };
        prop_assert!(base.validate().is_ok());

        // Fragment in authorization_endpoint is refused.
        let mut auth_frag = base.clone();
        auth_frag.authorization_endpoint = format!("https://{auth_host}/authorize#{frag}");
        prop_assert!(auth_frag.validate().is_err());

        // Fragment in redirect_uri is refused.
        let mut redir_frag = base.clone();
        redir_frag.redirect_uri = format!("https://{auth_host}/callback#{frag}");
        prop_assert!(redir_frag.validate().is_err());

        // Empty client_id is refused.
        let mut empty_client = base.clone();
        empty_client.policy.client_id = String::new();
        prop_assert!(empty_client.validate().is_err());

        // Excess leeway_secs is refused.
        let mut excess_leeway = base;
        excess_leeway.policy.leeway_secs = MAX_LEEWAY_SECS.saturating_add(extra_leeway);
        prop_assert!(excess_leeway.validate().is_err());
    }
}
