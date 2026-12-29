//! Phase 11 Completion cross-module property-based tests for
//! `oidc_relying_party`, `oidc_http`, and `opaque_accounts`.
//!
//! Refs #4405

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use id_core::login_binding::AuthAccount;
use id_core::oidc_login::IdTokenPolicy;
use id_core::opaque_login::OpaqueAccountRecord;
use id_store::oidc_http::{ProviderEndpoints, discovery_url};
use id_store::oidc_relying_party::OidcConfig;
use id_store::opaque_accounts::OpaqueAccountStore;
use proptest::prelude::*;
use redb::Database;
use tempfile::tempdir;

proptest! {
    #[test]
    fn oidc_config_validate_enforces_https_and_forbids_fragments(
        host in "[a-z][a-z0-9-]{1,12}",
        client_id in "[a-zA-Z0-9_-]{1,16}",
        frag in "[a-z0-9_-]{1,8}",
        port in 1024u16..65000,
    ) {
        let valid = OidcConfig {
            authorization_endpoint: format!("https://{host}.example/authorize"),
            redirect_uri: format!("http://127.0.0.1:{port}/callback"),
            policy: IdTokenPolicy {
                issuer: format!("https://{host}.example"),
                client_id: client_id.clone(),
                leeway_secs: 60,
            },
        };
        prop_assert!(valid.validate().is_ok());

        // Plain HTTP on non-loopback host is rejected.
        let mut plain_http = valid.clone();
        plain_http.authorization_endpoint = format!("http://{host}.example/authorize");
        prop_assert!(plain_http.validate().is_err());

        // Userinfo spoofing loopback is rejected.
        let mut spoofed = valid.clone();
        spoofed.redirect_uri = format!("http://localhost@{host}.example/callback");
        prop_assert!(spoofed.validate().is_err());

        // Fragments in authorization endpoint or redirect URI are rejected.
        let mut auth_frag = valid.clone();
        auth_frag.authorization_endpoint = format!("https://{host}.example/authorize#{frag}");
        prop_assert!(auth_frag.validate().is_err());

        let mut redir_frag = valid.clone();
        redir_frag.redirect_uri = format!("https://{host}.example/callback#{frag}");
        prop_assert!(redir_frag.validate().is_err());

        // Empty client_id is rejected.
        let mut empty_client = valid;
        empty_client.policy.client_id.clear();
        prop_assert!(empty_client.validate().is_err());
    }

    #[test]
    fn oidc_http_discovery_url_and_endpoints_parse_round_trip(
        host in "[a-z][a-z0-9-]{1,12}",
        trailing_slashes in 0usize..=3,
    ) {
        let base_issuer = format!("https://{host}.example");
        let with_slashes = format!("{base_issuer}{}", "/".repeat(trailing_slashes));
        prop_assert_eq!(
            discovery_url(&with_slashes),
            format!("{base_issuer}/.well-known/openid-configuration")
        );

        let doc = format!(
            r#"{{"issuer":"{base_issuer}","authorization_endpoint":"{base_issuer}/auth","token_endpoint":"{base_issuer}/token","jwks_uri":"{base_issuer}/jwks"}}"#
        );
        let parsed = ProviderEndpoints::parse(&doc, &base_issuer).unwrap();
        prop_assert_eq!(parsed.issuer, base_issuer.clone());
        prop_assert_eq!(parsed.authorization_endpoint, format!("{base_issuer}/auth"));
        prop_assert_eq!(parsed.token_endpoint, format!("{base_issuer}/token"));
        prop_assert_eq!(parsed.jwks_uri, format!("{base_issuer}/jwks"));

        // Mismatched issuer must fail.
        let wrong_issuer = format!("https://other-{host}.example");
        prop_assert!(ProviderEndpoints::parse(&doc, &wrong_issuer).is_err());

        // Insecure non-loopback HTTP token endpoint must fail.
        let insecure_doc = format!(
            r#"{{"issuer":"{base_issuer}","authorization_endpoint":"{base_issuer}/auth","token_endpoint":"http://{host}.example/token","jwks_uri":"{base_issuer}/jwks"}}"#
        );
        prop_assert!(ProviderEndpoints::parse(&insecure_doc, &base_issuer).is_err());
    }

    #[test]
    fn opaque_account_store_persists_records_and_rejects_oidc(
        user_a in "[a-z][a-z0-9_-]{1,12}",
        pw_file in prop::collection::vec(any::<u8>(), 0..64),
        wrapped_key in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("opaque_proptest.redb");
        let account_a = AuthAccount::opaque(&user_a).unwrap();
        let account_b = AuthAccount::opaque(&format!("{user_a}-other")).unwrap();
        let record = OpaqueAccountRecord {
            password_file: pw_file,
            wrapped_id_key: wrapped_key,
        };

        {
            let store = OpaqueAccountStore::new(Arc::new(Database::create(&db_path).unwrap())).unwrap();
            prop_assert_eq!(store.record(&account_a).unwrap(), None);
            store.put(&account_a, &record).unwrap();
            prop_assert_eq!(store.record(&account_a).unwrap(), Some(record.clone()));
            prop_assert_eq!(store.record(&account_b).unwrap(), None);

            let oidc = AuthAccount::oidc("https://accounts.example", "sub-123").unwrap();
            prop_assert!(store.record(&oidc).is_err());
            prop_assert!(store.put(&oidc, &record).is_err());
        }

        // Reopen database and verify persistence.
        let reopened = OpaqueAccountStore::new(Arc::new(Database::open(&db_path).unwrap())).unwrap();
        prop_assert_eq!(reopened.record(&account_a).unwrap(), Some(record));
        prop_assert_eq!(reopened.record(&account_b).unwrap(), None);
    }
}
