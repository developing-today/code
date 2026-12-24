//! Cross-module property-based integration tests covering `oidc_relying_party`
//! and `opaque_accounts`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use id_core::login_binding::AuthAccount;
use id_core::oidc_login::IdTokenPolicy;
use id_core::opaque_login::OpaqueAccountRecord;
use proptest::prelude::*;
use redb::Database;
use tempfile::tempdir;

use id_store::oidc_relying_party::OidcConfig;
use id_store::opaque_accounts::OpaqueAccountStore;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_oidc_config_validation_enforces_https_loopback_and_no_fragments(
        host in "[a-z]{3,10}\\.[a-z]{2,6}",
        path in "[a-z0-9/_-]{1,20}",
        client_id in "[a-z0-9_-]{1,16}",
        port in 1024u16..65000,
        leeway_secs in 0u64..300,
        loopback_kind in 0u8..3,
    ) {
        let https_cfg = OidcConfig {
            authorization_endpoint: format!("https://{host}/{path}"),
            redirect_uri: format!("https://{host}/cb/{path}"),
            policy: IdTokenPolicy {
                issuer: format!("https://{host}"),
                client_id: client_id.clone(),
                leeway_secs,
            },
        };
        prop_assert!(https_cfg.validate().is_ok());

        // Loopback http redirect URIs are accepted per RFC 8252.
        let loopback_uri = match loopback_kind {
            0 => format!("http://localhost:{port}/cb"),
            1 => format!("http://127.0.0.1:{port}/cb"),
            _ => format!("http://[::1]:{port}/cb"),
        };
        let mut loopback_cfg = https_cfg.clone();
        loopback_cfg.redirect_uri = loopback_uri;
        prop_assert!(loopback_cfg.validate().is_ok());

        // Empty client_id is rejected.
        let mut empty_client = https_cfg.clone();
        empty_client.policy.client_id.clear();
        prop_assert!(empty_client.validate().is_err());

        // Non-loopback plain http URLs (and userinfo-spoofed loopback) are rejected.
        let mut plain_http = https_cfg.clone();
        plain_http.authorization_endpoint = format!("http://{host}/{path}");
        prop_assert!(plain_http.validate().is_err());

        let mut spoofed = https_cfg.clone();
        spoofed.redirect_uri = format!("http://localhost@{host}/cb");
        prop_assert!(spoofed.validate().is_err());

        // Fragments in authorization_endpoint or redirect_uri are rejected.
        let mut auth_frag = https_cfg.clone();
        auth_frag.authorization_endpoint.push_str("#frag");
        prop_assert!(auth_frag.validate().is_err());

        let mut redir_frag = https_cfg;
        redir_frag.redirect_uri.push_str("#frag");
        prop_assert!(redir_frag.validate().is_err());
    }

    #[test]
    fn prop_opaque_account_store_roundtrip_overwrite_and_oidc_isolation(
        acct_a in "[a-z][a-z0-9_-]{1,16}",
        acct_b in "[a-z][a-z0-9_-]{1,16}",
        pw_1 in prop::collection::vec(any::<u8>(), 0..192),
        key_1 in prop::collection::vec(any::<u8>(), 0..192),
        pw_2 in prop::collection::vec(any::<u8>(), 0..192),
        key_2 in prop::collection::vec(any::<u8>(), 0..192),
        oidc_sub in "[a-z0-9]{4,20}",
    ) {
        prop_assume!(acct_a != acct_b);
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("opaque-xmod.redb");
        let a = AuthAccount::opaque(&acct_a).unwrap();
        let b = AuthAccount::opaque(&acct_b).unwrap();
        let oidc = AuthAccount::oidc("https://accounts.example", &oidc_sub).unwrap();

        let rec_1 = OpaqueAccountRecord {
            password_file: pw_1,
            wrapped_id_key: key_1,
        };
        let rec_2 = OpaqueAccountRecord {
            password_file: pw_2,
            wrapped_id_key: key_2,
        };

        {
            let db = Arc::new(Database::create(&db_path).unwrap());
            let store = OpaqueAccountStore::new(db).unwrap();
            prop_assert_eq!(store.record(&a).unwrap(), None);
            prop_assert!(store.record(&oidc).is_err());
            prop_assert!(store.put(&oidc, &rec_1).is_err());

            store.put(&a, &rec_1).unwrap();
            prop_assert_eq!(store.record(&a).unwrap(), Some(rec_1));
            prop_assert_eq!(store.record(&b).unwrap(), None);

            // Overwriting replaces cleanly without affecting unrelated accounts.
            store.put(&a, &rec_2).unwrap();
            prop_assert_eq!(store.record(&a).unwrap(), Some(rec_2.clone()));
        }

        // Reopen from disk preserves exact record bytes and OIDC isolation.
        let reopened = OpaqueAccountStore::new(Arc::new(Database::open(&db_path).unwrap())).unwrap();
        prop_assert_eq!(reopened.record(&a).unwrap(), Some(rec_2));
        prop_assert_eq!(reopened.record(&b).unwrap(), None);
        prop_assert!(reopened.record(&oidc).is_err());
    }
}
