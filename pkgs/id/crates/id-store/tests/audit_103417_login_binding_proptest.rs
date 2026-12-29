#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `id_store::login_binding` (run 103417).
//!
//! Covers `LoginBindingStore` enrolment, multi-generation key rotation,
//! durability across `redb::Database` reopen, `registry_snapshot` parity,
//! and duplicate-enrolment rejection.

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
    fn prop_login_binding_enrol_and_rotations_survive_reopen(
        username in "[a-z][a-z0-9_-]{2,14}",
        seed0 in any::<[u8; 32]>(),
        seed1 in any::<[u8; 32]>(),
        recovery_commitment in any::<[u8; 32]>(),
    ) {
        prop_assume!(seed0 != seed1);
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("login_binding.redb");
        let recovery = NoRecoveryThreshold;

        let account = AuthAccount::opaque(&username).unwrap();
        let session = AuthenticatedAccount::from_verified_login(account.clone());
        let key0 = SigningKey::from_bytes(&seed0);
        let key1 = SigningKey::from_bytes(&seed1);

        let enrol_stmt = BindingStatement {
            id_public_key: key0.verifying_key().to_bytes(),
            account: account.clone(),
            custody: CustodyProfile::UserHeld,
            recovery_commitment,
            generation: 1,
            prev: None,
        };
        let signed_enrol = SignedBinding::enrol(enrol_stmt, &key0).unwrap();

        {
            let db = Arc::new(Database::create(&db_path).unwrap());
            let store = LoginBindingStore::new(db).unwrap();
            prop_assert!(store.binding(&account, &recovery).unwrap().is_none());

            let first = store.enrol(&session, signed_enrol.clone(), &recovery).unwrap();
            prop_assert_eq!(first.statement.generation, 1);
            prop_assert_eq!(first.statement.id_public_key, key0.verifying_key().to_bytes());

            // Second enrolment for the same already-bound account must be rejected.
            prop_assert!(store.enrol(&session, signed_enrol, &recovery).is_err());

            let next_stmt = BindingStatement {
                id_public_key: key1.verifying_key().to_bytes(),
                generation: 2,
                prev: Some(first.statement_hash),
                ..first.statement
            };
            let signed_update = SignedBinding::update(next_stmt, &key1, &key0).unwrap();
            let updated = store.update(signed_update, &recovery).unwrap();
            prop_assert_eq!(updated.statement.generation, 2);
            prop_assert_eq!(updated.statement.id_public_key, key1.verifying_key().to_bytes());
        }

        let reopened_db = Arc::new(Database::open(&db_path).unwrap());
        let reopened = LoginBindingStore::new(reopened_db).unwrap();
        let stored = reopened.binding(&account, &recovery).unwrap().unwrap();
        prop_assert_eq!(stored.statement.generation, 2);
        prop_assert_eq!(stored.statement.id_public_key, key1.verifying_key().to_bytes());

        let snapshot = reopened.registry_snapshot(&recovery).unwrap();
        prop_assert_eq!(snapshot.binding(&account), Some(&stored));
    }
}
