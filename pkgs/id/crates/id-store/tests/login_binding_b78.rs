//! Integration contract tests for `id_store::login_binding` (Batch 78, Refs #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::sync::Arc;

use id_core::login_binding::{AuthAccount, NoRecoveryThreshold};
use id_store::login_binding::LoginBindingStore;
use redb::Database;
use tempfile::tempdir;

#[test]
fn fresh_binding_store_returns_none_and_empty_snapshot() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("bindings.redb");
    let db = Arc::new(Database::create(&db_path).unwrap());
    let store = LoginBindingStore::new(db).unwrap();

    let account = AuthAccount::Opaque {
        account_id: String::from("alice-b78"),
    };
    assert!(
        store
            .binding(&account, &NoRecoveryThreshold)
            .unwrap()
            .is_none()
    );

    let snapshot = store.registry_snapshot(&NoRecoveryThreshold).unwrap();
    assert!(snapshot.binding(&account).is_none());
}
