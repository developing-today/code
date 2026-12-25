//! Integration contract tests for `id_store::opaque_accounts` (Batch 78, Refs #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::sync::Arc;

use id_core::login_binding::AuthAccount;
use id_core::opaque_login::OpaqueAccountRecord;
use id_store::opaque_accounts::OpaqueAccountStore;
use redb::Database;
use tempfile::tempdir;

#[test]
fn opaque_account_put_get_and_reopen_roundtrip() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("opaque.redb");
    let account = AuthAccount::Opaque {
        account_id: String::from("bob-b78"),
    };
    let missing = AuthAccount::Opaque {
        account_id: String::from("charlie-b78"),
    };
    let record = OpaqueAccountRecord {
        password_file: vec![1, 2, 3, 4],
        wrapped_id_key: vec![5, 6, 7, 8],
    };

    {
        let db = Arc::new(Database::create(&db_path).unwrap());
        let store = OpaqueAccountStore::new(db).unwrap();
        assert!(format!("{store:?}").contains("OpaqueAccountStore"));
        assert!(store.record(&account).unwrap().is_none());

        store.put(&account, &record).unwrap();
        assert_eq!(store.record(&account).unwrap(), Some(record.clone()));
        assert!(store.record(&missing).unwrap().is_none());

        // Non-OPAQUE accounts must be rejected.
        let oidc = AuthAccount::Oidc {
            issuer: String::from("https://issuer.example"),
            subject_hash: [0x11u8; 32],
        };
        assert!(store.record(&oidc).is_err());
        assert!(store.put(&oidc, &record).is_err());
    }

    // Persisted record survives database reopen.
    let db = Arc::new(Database::open(&db_path).unwrap());
    let store = OpaqueAccountStore::new(db).unwrap();
    assert_eq!(store.record(&account).unwrap(), Some(record));
}
