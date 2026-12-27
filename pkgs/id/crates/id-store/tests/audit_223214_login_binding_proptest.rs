//! Additive property-based audit suite for `id_store::login_binding`
//! (run `223214`, Refs #13710, #4405, #20785).
//!
//! Covers `LoginBindingStore` enrolment, multi-generation key rotation,
//! reopen durability across `redb::Database`, `registry_snapshot` parity
//! with `binding()`, and duplicate-enrolment / wrong-signer rejection.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use ed25519_dalek::SigningKey;
use proptest::prelude::*;
use redb::Database;

use id_core::login_binding::{
    AuthAccount, AuthenticatedAccount, BindingStatement, CustodyProfile, NoRecoveryThreshold,
    SignedBinding,
};
use id_store::login_binding::LoginBindingStore;

fn account_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{2,18}"
}

fn key_seed() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

proptest! {
    #[test]
    fn enrol_rotate_and_reopen_matches_registry_snapshot(
        name in account_name(),
        seed1 in key_seed(),
        seed2 in key_seed(),
        recovery_commit in key_seed(),
    ) {
        prop_assume!(seed1 != seed2);
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("login_binding.redb");
        let db = Arc::new(Database::create(&db_path).unwrap());
        let recovery = NoRecoveryThreshold;

        let key1 = SigningKey::from_bytes(&seed1);
        let key2 = SigningKey::from_bytes(&seed2);
        let account = AuthAccount::opaque(&name).unwrap();
        let session = AuthenticatedAccount::from_verified_login(account.clone());

        let store = LoginBindingStore::new(db.clone()).unwrap();
        prop_assert!(store.binding(&account, &recovery).unwrap().is_none());

        let enrol_signed = SignedBinding::enrol(
            BindingStatement {
                id_public_key: key1.verifying_key().to_bytes(),
                account: account.clone(),
                custody: CustodyProfile::UserHeld,
                recovery_commitment: recovery_commit,
                generation: 1,
                prev: None,
            },
            &key1,
        )
        .unwrap();

        let first = store.enrol(&session, enrol_signed.clone(), &recovery).unwrap();
        prop_assert_eq!(first.statement.generation, 1);

        // Duplicate enrolment for the same account must be rejected without corrupting state.
        prop_assert!(store.enrol(&session, enrol_signed, &recovery).is_err());

        let next_statement = BindingStatement {
            id_public_key: key2.verifying_key().to_bytes(),
            generation: 2,
            prev: Some(first.statement_hash),
            ..first.statement
        };
        let rotated = store
            .update(
                SignedBinding::update(next_statement, &key2, &key1).unwrap(),
                &recovery,
            )
            .unwrap();
        prop_assert_eq!(rotated.statement.generation, 2);

        let snap = store.registry_snapshot(&recovery).unwrap();
        prop_assert_eq!(snap.binding(&account).cloned(), Some(rotated.clone()));

        drop(store);
        drop(db);

        let reopened = LoginBindingStore::new(Arc::new(Database::open(&db_path).unwrap())).unwrap();
        let loaded = reopened.binding(&account, &recovery).unwrap().unwrap();
        prop_assert_eq!(loaded, rotated);
    }

    #[test]
    fn unauthorized_rotation_signer_is_rejected_without_mutation(
        name in account_name(),
        seed1 in key_seed(),
        seed2 in key_seed(),
        rogue_seed in key_seed(),
    ) {
        prop_assume!(seed1 != seed2 && rogue_seed != seed1);
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("login_binding_rogue.redb");
        let db = Arc::new(Database::create(&db_path).unwrap());
        let recovery = NoRecoveryThreshold;

        let key1 = SigningKey::from_bytes(&seed1);
        let key2 = SigningKey::from_bytes(&seed2);
        let rogue = SigningKey::from_bytes(&rogue_seed);
        let account = AuthAccount::opaque(&name).unwrap();
        let session = AuthenticatedAccount::from_verified_login(account.clone());

        let store = LoginBindingStore::new(db).unwrap();
        let first = store
            .enrol(
                &session,
                SignedBinding::enrol(
                    BindingStatement {
                        id_public_key: key1.verifying_key().to_bytes(),
                        account: account.clone(),
                        custody: CustodyProfile::UserHeld,
                        recovery_commitment: [7; 32],
                        generation: 1,
                        prev: None,
                    },
                    &key1,
                )
                .unwrap(),
                &recovery,
            )
            .unwrap();

        let bad_next = BindingStatement {
            id_public_key: key2.verifying_key().to_bytes(),
            generation: 2,
            prev: Some(first.statement_hash),
            ..first.statement.clone()
        };
        let bad_update = SignedBinding::update(bad_next, &key2, &rogue).unwrap();
        prop_assert!(store.update(bad_update, &recovery).is_err());

        // Persisted state remains at generation 1 with key1.
        let current = store.binding(&account, &recovery).unwrap().unwrap();
        prop_assert_eq!(current, first);
    }
}
