#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based tests for `login_authorizer`,
//! `oidc_relying_party`, and `opaque_accounts`.

use std::sync::Arc;

use id_store::login_authorizer::{
    MAX_LOGIN_SESSIONS, MAX_PENDING_LOGINS, MAX_PENDING_OIDC_LOGINS,
};
use id_store::oidc_relying_party::MAX_TOKEN_RESPONSE_BYTES;
use id_store::opaque_accounts::OpaqueAccountStore;
use proptest::prelude::*;
use redb::Database;

proptest! {
    #[test]
    fn opaque_account_store_opens_and_reopens_cleanly_on_redb(
        stem in "[a-z0-9_-]{1,24}",
    ) {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join(format!("{stem}.redb"));

        {
            let db = Arc::new(Database::create(&db_path).unwrap());
            let _store = OpaqueAccountStore::new(db).unwrap();
        }
        {
            let db = Arc::new(Database::open(&db_path).unwrap());
            let _store = OpaqueAccountStore::new(db).unwrap();
        }
    }
}

#[test]
fn login_and_oidc_capacity_constants_match_contract() {
    assert_eq!(MAX_PENDING_LOGINS, 1024);
    assert_eq!(MAX_LOGIN_SESSIONS, 1024);
    assert_eq!(MAX_PENDING_OIDC_LOGINS, 1024);
    assert_eq!(MAX_TOKEN_RESPONSE_BYTES, 64 * 1024);
}
