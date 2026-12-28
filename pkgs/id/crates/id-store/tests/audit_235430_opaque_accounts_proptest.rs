#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit suite for `id_store::opaque_accounts`.
//!
//! Verifies lossless length-prefixed persistence across database reopens,
//! overwrite semantics, empty-payload boundary handling, multi-account
//! isolation, and rejection of non-OPAQUE (`AuthAccount::Oidc`) accounts.

use std::sync::Arc;

use id_core::login_binding::AuthAccount;
use id_core::opaque_login::OpaqueAccountRecord;
use id_store::opaque_accounts::OpaqueAccountStore;
use proptest::prelude::*;
use redb::Database;
use tempfile::tempdir;

fn arb_username() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_]{2,18}"
}

fn arb_record() -> impl Strategy<Value = OpaqueAccountRecord> {
    (
        prop::collection::vec(any::<u8>(), 0..=256),
        prop::collection::vec(any::<u8>(), 0..=256),
    )
        .prop_map(|(password_file, wrapped_id_key)| OpaqueAccountRecord {
            password_file,
            wrapped_id_key,
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn prop_put_overwrite_and_reopen_roundtrip(
        username in arb_username(),
        first in arb_record(),
        second in arb_record(),
    ) {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("opaque.redb");
        let account = AuthAccount::opaque(&username).unwrap();

        {
            let db = Arc::new(Database::create(&db_path).unwrap());
            let store = OpaqueAccountStore::new(db).unwrap();
            prop_assert_eq!(store.record(&account).unwrap(), None);

            store.put(&account, &first).unwrap();
            prop_assert_eq!(store.record(&account).unwrap(), Some(first));

            store.put(&account, &second).unwrap();
            prop_assert_eq!(store.record(&account).unwrap(), Some(second.clone()));
        }

        let reopened = OpaqueAccountStore::new(Arc::new(Database::open(&db_path).unwrap())).unwrap();
        prop_assert_eq!(reopened.record(&account).unwrap(), Some(second));
    }

    #[test]
    fn prop_multi_account_isolation(
        entries in prop::collection::btree_map(arb_username(), arb_record(), 2..=5),
        absent_name in arb_username(),
    ) {
        prop_assume!(!entries.contains_key(&absent_name));
        let dir = tempdir().unwrap();
        let db = Arc::new(Database::create(dir.path().join("opaque-multi.redb")).unwrap());
        let store = OpaqueAccountStore::new(db).unwrap();

        for (name, rec) in &entries {
            let acct = AuthAccount::opaque(name).unwrap();
            store.put(&acct, rec).unwrap();
        }

        for (name, rec) in &entries {
            let acct = AuthAccount::opaque(name).unwrap();
            let got_record = store.record(&acct).unwrap();
            prop_assert_eq!(got_record.as_ref(), Some(rec));
        }

        let absent = AuthAccount::opaque(&absent_name).unwrap();
        prop_assert_eq!(store.record(&absent).unwrap(), None);
    }

    #[test]
    fn prop_oidc_accounts_rejected_for_put_and_record(
        subject in "[a-zA-Z0-9_-]{4,24}",
        rec in arb_record(),
    ) {
        let dir = tempdir().unwrap();
        let db = Arc::new(Database::create(dir.path().join("opaque-oidc.redb")).unwrap());
        let store = OpaqueAccountStore::new(db).unwrap();

        let oidc = AuthAccount::oidc("https://accounts.google.com", &subject).unwrap();
        prop_assert!(store.record(&oidc).is_err());
        prop_assert!(store.put(&oidc, &rec).is_err());
    }
}
