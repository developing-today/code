//! Property-based audit suite for `id_store::oidc_relying_party` (run 003534).
//!
//! Audited module: `pkgs/id/crates/id-store/src/oidc_relying_party.rs`
//! Refs #13710, #5885, #23865, #4405, #20785

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_core::oidc_login::{IdTokenPolicy, MAX_LEEWAY_SECS};
use id_store::oidc_relying_party::{MAX_TOKEN_RESPONSE_BYTES, OidcConfig};
use proptest::prelude::*;

fn valid_config(leeway_secs: u64) -> OidcConfig {
    OidcConfig {
        authorization_endpoint: "https://accounts.example/authorize".to_owned(),
        redirect_uri: "https://id.example/login/oidc/callback".to_owned(),
        policy: IdTokenPolicy {
            issuer: "https://accounts.example".to_owned(),
            client_id: "id-client".to_owned(),
            leeway_secs,
        },
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `OidcConfig::validate` accepts `leeway_secs <= MAX_LEEWAY_SECS` and rejects
    /// any value strictly greater than `MAX_LEEWAY_SECS`.
    #[test]
    fn config_validate_enforces_leeway_ceiling(
        leeway in prop_oneof![
            0u64..=MAX_LEEWAY_SECS,
            (MAX_LEEWAY_SECS + 1)..=(MAX_LEEWAY_SECS + 10_000),
            Just(u64::MAX),
        ],
        client_id in "[a-zA-Z0-9_-]{1,24}",
    ) {
        let mut cfg = valid_config(leeway);
        cfg.policy.client_id = client_id;
        let res = cfg.validate();
        if leeway <= MAX_LEEWAY_SECS {
            prop_assert!(res.is_ok());
        } else {
            prop_assert!(res.is_err());
        }
    }

    /// Plain `http://` URLs are accepted ONLY on loopback hosts (`localhost`,
    /// `127.0.0.1`, `[::1]`) and rejected for all non-loopback hosts or spoofed
    /// prefixes / userinfo tricks.
    #[test]
    fn config_validate_loopback_and_non_loopback_http_rules(
        port in 1u16..=65535,
        path in "[a-z0-9/_-]{1,16}",
        non_loopback_host in "[a-z]{3,10}\\.example",
        field_idx in 0usize..3,
    ) {
        for loopback_host in ["localhost", "127.0.0.1", "[::1]"] {
            let mut cfg = valid_config(0);
            let url = format!("http://{loopback_host}:{port}/{path}");
            match field_idx {
                0 => cfg.authorization_endpoint = url,
                1 => cfg.redirect_uri = url,
                _ => cfg.policy.issuer = url,
            }
            prop_assert!(cfg.validate().is_ok());
        }

        // Non-loopback plain HTTP must fail
        let mut bad = valid_config(0);
        let bad_url = format!("http://{non_loopback_host}/{path}");
        match field_idx {
            0 => bad.authorization_endpoint = bad_url,
            1 => bad.redirect_uri = bad_url,
            _ => bad.policy.issuer = bad_url,
        }
        prop_assert!(bad.validate().is_err());

        // Userinfo spoofing `http://localhost@non_loopback` must fail
        let mut spoof = valid_config(0);
        let spoof_url = format!("http://localhost@{non_loopback_host}/{path}");
        match field_idx {
            0 => spoof.authorization_endpoint = spoof_url,
            1 => spoof.redirect_uri = spoof_url,
            _ => spoof.policy.issuer = spoof_url,
        }
        prop_assert!(spoof.validate().is_err());
    }

    /// Fragments (`#...`) in `authorization_endpoint` or `redirect_uri` are always
    /// rejected, as are empty `client_id` and non-http(s) schemes.
    #[test]
    fn config_validate_rejects_fragments_empty_client_and_bad_schemes(
        frag in "[a-z0-9_-]{0,16}",
        scheme in prop_oneof![Just("ftp"), Just("file"), Just("javascript"), Just("ws")],
        host in "[a-z]{3,10}\\.example",
    ) {
        let mut auth_frag = valid_config(0);
        auth_frag.authorization_endpoint = format!("https://{host}/authorize#{frag}");
        prop_assert!(auth_frag.validate().is_err());

        let mut redir_frag = valid_config(0);
        redir_frag.redirect_uri = format!("https://{host}/cb#{frag}");
        prop_assert!(redir_frag.validate().is_err());

        let mut bad_scheme = valid_config(0);
        bad_scheme.authorization_endpoint = format!("{scheme}://{host}/authorize");
        prop_assert!(bad_scheme.validate().is_err());

        let mut empty_client = valid_config(0);
        empty_client.policy.client_id.clear();
        prop_assert!(empty_client.validate().is_err());

        prop_assert_eq!(MAX_TOKEN_RESPONSE_BYTES, 64 * 1024);
    }
}
