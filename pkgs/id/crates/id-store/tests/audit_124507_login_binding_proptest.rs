#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit suite for `id_store::login_binding`
//! (`pkgs/id/crates/id-store/src/login_binding.rs`).
//!
//! Run telemetry: model=Gemini (generic runtime), UTC=2026-12-26T12:45:07Z,
//! local=2026-12-26T06:45:07-06:00.
//!
//! # ABI Boundary Note
//!
//! Host-side Rust property tests exercising `LoginBindingStore` and
//! `id_core::login_binding` types strictly above the Roc host ABI defined in
//! `pkgs/id/examples/roc-world/ABI.md` and `pkgs/id/examples/roc-world/platform.roc`.
//! No C/Wasm FFI symbols or Roc platform bindings are declared or crossed here.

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
    "[a-z][a-z0-9_-]{1,14}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn prop_enrol_rotate_reopen_persistence_and_snapshot_agreement(
        user in arb_username(),
        seed1 in any::<u8>(),
        seed2 in any::<u8>(),
        commitment in prop::array::uniform32(any::<u8>()),
    ) {
        prop_assume!(seed1 != seed2);
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("login_binding.redb");
        let recovery = NoRecoveryThreshold;
        let account = AuthAccount::opaque(&user).unwrap();
        let session = AuthenticatedAccount::from_verified_login(account.clone());

        let key1 = SigningKey::from_bytes(&[seed1; 32]);
        let key2 = SigningKey::from_bytes(&[seed2; 32]);

        let expected_hash;
        {
            let db = Arc::new(Database::create(&db_path).unwrap());
            let store = LoginBindingStore::new(db).unwrap();

            // Initially absent
            prop_assert_eq!(store.binding(&account, &recovery).unwrap(), None);

            let enrol_stmt = BindingStatement {
                id_public_key: key1.verifying_key().to_bytes(),
                account: account.clone(),
                custody: CustodyProfile::UserHeld,
                recovery_commitment: commitment,
                generation: 1,
                prev: None,
            };
            let signed1 = SignedBinding::enrol(enrol_stmt, &key1).unwrap();
            let stored1 = store.enrol(&session, signed1, &recovery).unwrap();
            prop_assert_eq!(stored1.statement.generation, 1);
            prop_assert_eq!(stored1.statement.id_public_key, key1.verifying_key().to_bytes());

            let next_stmt = BindingStatement {
                id_public_key: key2.verifying_key().to_bytes(),
                generation: 2,
                prev: Some(stored1.statement_hash),
                ..stored1.statement
            };
            let signed2 = SignedBinding::update(next_stmt, &key2, &key1).unwrap();
            let stored2 = store.update(signed2, &recovery).unwrap();
            prop_assert_eq!(stored2.statement.generation, 2);
            expected_hash = stored2.statement_hash;

            // Registry snapshot agrees with direct binding lookup.
            let snap = store.registry_snapshot(&recovery).unwrap();
            let from_snap = snap.binding(&account).unwrap();
            prop_assert_eq!(from_snap.statement_hash, expected_hash);
            prop_assert_eq!(from_snap.statement.generation, 2);
        }

        // Reopen database from disk and verify exact state survives.
        let reopened_db = Arc::new(Database::open(&db_path).unwrap());
        let reopened = LoginBindingStore::new(reopened_db).unwrap();
        let persisted = reopened.binding(&account, &recovery).unwrap().unwrap();
        prop_assert_eq!(persisted.statement.generation, 2);
        prop_assert_eq!(persisted.statement.id_public_key, key2.verifying_key().to_bytes());
        prop_assert_eq!(persisted.statement.recovery_commitment, commitment);
        prop_assert_eq!(persisted.statement_hash, expected_hash);
    }

    #[test]
    fn prop_duplicate_enrol_and_unauthorised_update_preserve_persisted_binding(
        user in arb_username(),
        seed1 in any::<u8>(),
        rogue_seed in any::<u8>(),
        next_seed in any::<u8>(),
    ) {
        prop_assume!(seed1 != rogue_seed && seed1 != next_seed && rogue_seed != next_seed);
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("fail_closed.redb");
        let recovery = NoRecoveryThreshold;
        let account = AuthAccount::opaque(&user).unwrap();
        let session = AuthenticatedAccount::from_verified_login(account.clone());

        let key1 = SigningKey::from_bytes(&[seed1; 32]);
        let rogue = SigningKey::from_bytes(&[rogue_seed; 32]);
        let next_key = SigningKey::from_bytes(&[next_seed; 32]);

        let db = Arc::new(Database::create(&db_path).unwrap());
        let store = LoginBindingStore::new(db).unwrap();

        let stmt1 = BindingStatement {
            id_public_key: key1.verifying_key().to_bytes(),
            account: account.clone(),
            custody: CustodyProfile::UserHeld,
            recovery_commitment: [0x11; 32],
            generation: 1,
            prev: None,
        };
        let stored1 = store
            .enrol(&session, SignedBinding::enrol(stmt1.clone(), &key1).unwrap(), &recovery)
            .unwrap();

        // Duplicate enrol must fail closed.
        let dup_signed = SignedBinding::enrol(stmt1, &key1).unwrap();
        prop_assert!(store.enrol(&session, dup_signed, &recovery).is_err());

        // Update authorised by rogue key instead of current key1 must fail closed.
        let bad_next = BindingStatement {
            id_public_key: next_key.verifying_key().to_bytes(),
            generation: 2,
            prev: Some(stored1.statement_hash),
            ..stored1.statement.clone()
        };
        let bad_update = SignedBinding::update(bad_next, &next_key, &rogue).unwrap();
        prop_assert!(store.update(bad_update, &recovery).is_err());

        // Persisted state remains generation 1 with key1.
        let after = store.binding(&account, &recovery).unwrap().unwrap();
        prop_assert_eq!(after.statement.generation, 1);
        prop_assert_eq!(after.statement.id_public_key, key1.verifying_key().to_bytes());
    }

    #[test]
    fn prop_multi_account_isolation_across_reopen(
        user_a in arb_username(),
        user_b in arb_username(),
        user_c in arb_username(),
        seed_a in any::<u8>(),
        seed_b in any::<u8>(),
    ) {
        prop_assume!(user_a != user_b && user_a != user_c && user_b != user_c);
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("multi.redb");
        let recovery = NoRecoveryThreshold;

        let acct_a = AuthAccount::opaque(&user_a).unwrap();
        let acct_b = AuthAccount::opaque(&user_b).unwrap();
        let acct_c = AuthAccount::opaque(&user_c).unwrap();
        let key_a = SigningKey::from_bytes(&[seed_a; 32]);
        let key_b = SigningKey::from_bytes(&[seed_b; 32]);

        {
            let db = Arc::new(Database::create(&db_path).unwrap());
            let store = LoginBindingStore::new(db).unwrap();
            let sa = SignedBinding::enrol(
                BindingStatement {
                    id_public_key: key_a.verifying_key().to_bytes(),
                    account: acct_a.clone(),
                    custody: CustodyProfile::UserHeld,
                    recovery_commitment: [1; 32],
                    generation: 1,
                    prev: None,
                },
                &key_a,
            )
            .unwrap();
            let sb = SignedBinding::enrol(
                BindingStatement {
                    id_public_key: key_b.verifying_key().to_bytes(),
                    account: acct_b.clone(),
                    custody: CustodyProfile::UserHeld,
                    recovery_commitment: [2; 32],
                    generation: 1,
                    prev: None,
                },
                &key_b,
            )
            .unwrap();
            store
                .enrol(&AuthenticatedAccount::from_verified_login(acct_a.clone()), sa, &recovery)
                .unwrap();
            store
                .enrol(&AuthenticatedAccount::from_verified_login(acct_b.clone()), sb, &recovery)
                .unwrap();
        }

        let reopened = LoginBindingStore::new(Arc::new(Database::open(&db_path).unwrap())).unwrap();
        prop_assert_eq!(
            reopened.binding(&acct_a, &recovery).unwrap().unwrap().statement.id_public_key,
            key_a.verifying_key().to_bytes()
        );
        prop_assert_eq!(
            reopened.binding(&acct_b, &recovery).unwrap().unwrap().statement.id_public_key,
            key_b.verifying_key().to_bytes()
        );
        prop_assert_eq!(reopened.binding(&acct_c, &recovery).unwrap(), None);
    }
}
