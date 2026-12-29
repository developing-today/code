//! Property-based tests for `id_store::login_binding::LoginBindingStore` persistence and rotation.
//!
//! Producer audit batch: 2026-12-25T22:52:04Z (Refs #4405, #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use ed25519_dalek::SigningKey;
use id_core::login_binding::{
    AuthAccount, AuthenticatedAccount, BindingStatement, CustodyProfile, NoRecoveryThreshold,
    SignedBinding,
};
use id_store::login_binding::LoginBindingStore;
use proptest::prelude::*;
use redb::Database;
use tempfile::tempdir;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn enrol_rotate_and_reopen_roundtrip_preserves_latest_generation(
        account_name in "[a-z][a-z0-9_-]{1,12}",
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        commitment in any::<[u8; 32]>(),
    ) {
        prop_assume!(seed_a != seed_b);

        let dir = tempdir().unwrap();
        let db_path = dir.path().join("login_binding.redb");
        let db = Arc::new(Database::create(&db_path).unwrap());
        let recovery = NoRecoveryThreshold;

        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let account = AuthAccount::opaque(&account_name).expect("valid opaque account");
        let session = AuthenticatedAccount::from_verified_login(account.clone());

        let store = LoginBindingStore::new(db.clone()).unwrap();
        prop_assert!(store.binding(&account, &recovery).unwrap().is_none());

        let enrol_stmt = BindingStatement {
            id_public_key: key_a.verifying_key().to_bytes(),
            account: account.clone(),
            custody: CustodyProfile::UserHeld,
            recovery_commitment: commitment,
            generation: 1,
            prev: None,
        };
        let signed_enrol = SignedBinding::enrol(enrol_stmt, &key_a).unwrap();
        let first = store.enrol(&session, signed_enrol.clone(), &recovery).unwrap();
        prop_assert_eq!(first.statement.generation, 1);

        // Re-enrolling an already-bound account must be refused without mutating state.
        prop_assert!(store.enrol(&session, signed_enrol, &recovery).is_err());

        // Rotate to key_b (generation 2).
        let next_stmt = BindingStatement {
            id_public_key: key_b.verifying_key().to_bytes(),
            generation: 2,
            prev: Some(first.statement_hash),
            ..first.statement
        };
        let signed_update = SignedBinding::update(next_stmt, &key_b, &key_a).unwrap();
        let rotated = store.update(signed_update, &recovery).unwrap();
        prop_assert_eq!(rotated.statement.generation, 2);

        drop(store);
        drop(db);

        // Reopen database and verify binding and registry_snapshot agree.
        let reopened = LoginBindingStore::new(Arc::new(Database::open(&db_path).unwrap())).unwrap();
        let stored = reopened.binding(&account, &recovery).unwrap().expect("persisted binding");
        prop_assert_eq!(stored.statement.generation, 2);
        prop_assert_eq!(stored.statement.id_public_key, key_b.verifying_key().to_bytes());
        prop_assert_eq!(stored.statement.recovery_commitment, commitment);

        let snap = reopened.registry_snapshot(&recovery).unwrap();
        prop_assert_eq!(snap.binding(&account), Some(&stored));
    }
}
