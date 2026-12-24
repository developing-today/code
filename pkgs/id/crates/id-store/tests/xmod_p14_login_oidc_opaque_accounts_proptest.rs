//! Phase 14 cross-module property-based integration tests for
//! `login_authorizer`, `login_binding`, `login_client`, `login_wire`,
//! `oidc_http`, `oidc_relying_party`, and `opaque_accounts` (`Refs #4405`).

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used, missing_docs)]

use std::sync::Arc;

use id_core::login_binding::AuthAccount;
use id_core::opaque_login::OpaqueAccountRecord;
use id_store::login_authorizer::{
    LoginRequest, LoginRoute, MAX_LOGIN_SESSIONS, MAX_PENDING_LOGINS, MAX_PENDING_OIDC_LOGINS,
};
use id_store::login_wire::{MAX_BODY_BYTES, decode_request, encode_request};
use id_store::oidc_http::discovery_url;
use id_store::opaque_accounts::OpaqueAccountStore;
use proptest::prelude::*;
use redb::Database;
use tempfile::tempdir;

fn ascii_text(min: usize, max: usize) -> impl Strategy<Value = String> {
    proptest::collection::vec(0x21u8..=0x7eu8, min..=max)
        .prop_map(|bytes| String::from_utf8(bytes).unwrap())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `login_wire` request codecs must round-trip `OidcLoginFinish` and
    /// `OpaqueLoginFinish` within `MAX_BODY_BYTES` and keep route limits stable.
    #[test]
    fn prop_login_wire_roundtrip_and_authorizer_limits(
        state in ascii_text(1, 128),
        code in ascii_text(1, 128),
        handle in ascii_text(1, 64),
        finalization in prop::collection::vec(any::<u8>(), 0..=256),
        host in "[a-z][a-z0-9-]{0,16}",
    ) {
        prop_assert_eq!(MAX_PENDING_LOGINS, 1024);
        prop_assert_eq!(MAX_LOGIN_SESSIONS, 1024);
        prop_assert_eq!(MAX_PENDING_OIDC_LOGINS, 1024);

        let oidc_req = LoginRequest::OidcLoginFinish {
            state: state.clone(),
            code: code.clone(),
        };
        let (route, body) = encode_request(&oidc_req).unwrap();
        prop_assert_eq!(route, LoginRoute::OidcLoginFinish);
        prop_assert!(body.len() <= MAX_BODY_BYTES);
        match decode_request(route, &body).unwrap() {
            LoginRequest::OidcLoginFinish { state: s, code: c } => {
                prop_assert_eq!(s, state);
                prop_assert_eq!(c, code);
            }
            other => prop_assert!(false, "unexpected decoded request: {:?}", other),
        }

        let opaque_req = LoginRequest::OpaqueLoginFinish {
            handle: handle.clone(),
            finalization: finalization.clone(),
        };
        let (op_route, op_body) = encode_request(&opaque_req).unwrap();
        prop_assert_eq!(op_route, LoginRoute::OpaqueLoginFinish);
        prop_assert!(op_body.len() <= MAX_BODY_BYTES);
        match decode_request(op_route, &op_body).unwrap() {
            LoginRequest::OpaqueLoginFinish { handle: h, finalization: f } => {
                prop_assert_eq!(h, handle);
                prop_assert_eq!(f, finalization);
            }
            other => prop_assert!(false, "unexpected decoded request: {:?}", other),
        }

        let issuer = format!("https://{host}.example");
        let disc = discovery_url(&issuer).unwrap();
        prop_assert!(disc.ends_with("/.well-known/openid-configuration"));
    }

    /// `OpaqueAccountStore` must persist arbitrary OPAQUE records across
    /// database reopen and reject non-OPAQUE `AuthAccount::Oidc` keys.
    #[test]
    fn prop_opaque_account_store_reopen_and_oidc_rejection(
        account_id in "[a-z0-9_-]{1,24}",
        password_file in prop::collection::vec(any::<u8>(), 1..=64),
        wrapped_id_key in prop::collection::vec(any::<u8>(), 1..=64),
        subject_hash in any::<[u8; 32]>(),
    ) {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("opaque-p14.redb");
        let account = AuthAccount::Opaque { account_id };
        let record = OpaqueAccountRecord {
            password_file,
            wrapped_id_key,
        };
        let oidc = AuthAccount::Oidc {
            issuer: String::from("https://issuer.example"),
            subject_hash,
        };

        {
            let db = Arc::new(Database::create(&db_path).unwrap());
            let store = OpaqueAccountStore::new(db).unwrap();
            prop_assert!(store.record(&account).unwrap().is_none());
            store.put(&account, &record).unwrap();
            prop_assert_eq!(store.record(&account).unwrap(), Some(record.clone()));
            prop_assert!(store.record(&oidc).is_err());
            prop_assert!(store.put(&oidc, &record).is_err());
        }

        let db = Arc::new(Database::open(&db_path).unwrap());
        let store = OpaqueAccountStore::new(db).unwrap();
        prop_assert_eq!(store.record(&account).unwrap(), Some(record));
    }
}
