#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit suite for `id_store::login_binding`.
//!
//! Verifies durable enrolment, multi-generation key rotation, stale-key
//! rejection, multi-account isolation, and snapshot/read consistency across
//! database reopens.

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

fn arb_username() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_]{2,18}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn prop_enrol_persists_across_reopen_and_matches_snapshot(
        username in arb_username(),
        key_seed in any::<[u8; 32]>(),
        recovery_commitment in any::<[u8; 32]>(),
    ) {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("login-binding.redb");
        let recovery = NoRecoveryThreshold;

        let key = SigningKey::from_bytes(&key_seed);
        let account = AuthAccount::opaque(&username).unwrap();
        let session = AuthenticatedAccount::from_verified_login(account.clone());
        let statement = BindingStatement {
            id_public_key: key.verifying_key().to_bytes(),
            account: account.clone(),
            custody: CustodyProfile::UserHeld,
            recovery_commitment,
            generation: 1,
            prev: None,
        };
        let signed = SignedBinding::enrol(statement.clone(), &key).unwrap();

        let enrolled = {
            let db = Arc::new(Database::create(&db_path).unwrap());
            let store = LoginBindingStore::new(db).unwrap();
            prop_assert!(store.binding(&account, &recovery).unwrap().is_none());
            let stored = store.enrol(&session, signed.clone(), &recovery).unwrap();
            prop_assert_eq!(stored.statement.generation, 1);
            prop_assert_eq!(stored.statement.id_public_key, key.verifying_key().to_bytes());
            // Duplicate enrolment of the same account must be rejected.
            prop_assert!(store.enrol(&session, signed, &recovery).is_err());
            stored
        };

        let reopened_db = Arc::new(Database::open(&db_path).unwrap());
        let reopened = LoginBindingStore::new(reopened_db).unwrap();
        let read_back = reopened.binding(&account, &recovery).unwrap().unwrap();
        prop_assert_eq!(&read_back, &enrolled);

        let snapshot = reopened.registry_snapshot(&recovery).unwrap();
        prop_assert_eq!(snapshot.binding(&account), Some(&enrolled));
    }

    #[test]
    fn prop_key_rotation_chain_preserves_latest_generation_and_rejects_stale_key(
        username in arb_username(),
        seeds in prop::collection::vec(any::<[u8; 32]>(), 2..=5),
        recovery_commitment in any::<[u8; 32]>(),
    ) {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("login-rotation.redb");
        let recovery = NoRecoveryThreshold;

        let account = AuthAccount::opaque(&username).unwrap();
        let session = AuthenticatedAccount::from_verified_login(account.clone());
        let first_key = SigningKey::from_bytes(&seeds[0]);

        let db = Arc::new(Database::create(&db_path).unwrap());
        let store = LoginBindingStore::new(db).unwrap();

        let mut current = store
            .enrol(
                &session,
                SignedBinding::enrol(
                    BindingStatement {
                        id_public_key: first_key.verifying_key().to_bytes(),
                        account: account.clone(),
                        custody: CustodyProfile::UserHeld,
                        recovery_commitment,
                        generation: 1,
                        prev: None,
                    },
                    &first_key,
                )
                .unwrap(),
                &recovery,
            )
            .unwrap();

        let mut prev_key = first_key;
        for (idx, seed) in seeds.iter().enumerate().skip(1) {
            let next_key = SigningKey::from_bytes(seed);
            let next_gen = u64::try_from(idx + 1).unwrap();
            let next_stmt = BindingStatement {
                id_public_key: next_key.verifying_key().to_bytes(),
                generation: next_gen,
                prev: Some(current.statement_hash),
                ..current.statement.clone()
            };
            let signed = SignedBinding::update(next_stmt, &next_key, &prev_key).unwrap();
            current = store.update(signed, &recovery).unwrap();
            prop_assert_eq!(current.statement.generation, next_gen);
            prev_key = next_key;
        }

        // If the final key differs from the original key, signing with the stale
        // first key must be rejected.
        let original_key = SigningKey::from_bytes(&seeds[0]);
        if original_key.verifying_key() != prev_key.verifying_key() {
            let bogus_new = SigningKey::from_bytes(&[0xAB; 32]);
            let stale_stmt = BindingStatement {
                id_public_key: bogus_new.verifying_key().to_bytes(),
                generation: current.statement.generation + 1,
                prev: Some(current.statement_hash),
                ..current.statement.clone()
            };
            let stale_signed =
                SignedBinding::update(stale_stmt, &bogus_new, &original_key).unwrap();
            prop_assert!(store.update(stale_signed, &recovery).is_err());
        }

        let persisted = store.binding(&account, &recovery).unwrap().unwrap();
        prop_assert_eq!(persisted, current);
    }

    #[test]
    fn prop_multi_account_isolation_in_single_store(
        names in prop::collection::btree_set(arb_username(), 2..=4),
        base_byte in any::<u8>(),
    ) {
        let dir = tempdir().unwrap();
        let db = Arc::new(Database::create(dir.path().join("multi.redb")).unwrap());
        let store = LoginBindingStore::new(db).unwrap();
        let recovery = NoRecoveryThreshold;

        let mut expected = Vec::new();
        for (i, name) in names.into_iter().enumerate() {
            let seed = [base_byte.wrapping_add(u8::try_from(i).unwrap()); 32];
            let key = SigningKey::from_bytes(&seed);
            let account = AuthAccount::opaque(&name).unwrap();
            let session = AuthenticatedAccount::from_verified_login(account.clone());
            let signed = SignedBinding::enrol(
                BindingStatement {
                    id_public_key: key.verifying_key().to_bytes(),
                    account: account.clone(),
                    custody: CustodyProfile::UserHeld,
                    recovery_commitment: [u8::try_from(i).unwrap(); 32],
                    generation: 1,
                    prev: None,
                },
                &key,
            )
            .unwrap();
            let stored = store.enrol(&session, signed, &recovery).unwrap();
            expected.push((account, stored));
        }

        let snapshot = store.registry_snapshot(&recovery).unwrap();
        for (account, stored) in &expected {
            let got_binding = store.binding(account, &recovery).unwrap();
            prop_assert_eq!(got_binding.as_ref(), Some(stored));
            prop_assert_eq!(snapshot.binding(account), Some(stored));
        }
    }
}
