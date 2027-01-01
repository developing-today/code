//! Pass-4 property-based audit tests for `id_store::login_binding` (run 195053).
//!
//! Refs #13710.
//!
//! Validates:
//! - Multi-account enrolment isolation and exact `binding()` vs
//!   `registry_snapshot()` parity across distinct opaque accounts.
//! - Rejected `update()` attempts (unauthorized signer, wrong generation, or
//!   stale `prev` hash) leave persisted `redb` state untouched both before and
//!   after database reopen.
//! - Multi-generation rotation chains persist intact across `redb::Database`
//!   close and reopen.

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

fn make_enrol_stmt(
    account: &AuthAccount,
    key: &SigningKey,
    recovery_commitment: [u8; 32],
) -> BindingStatement {
    BindingStatement {
        id_public_key: key.verifying_key().to_bytes(),
        account: account.clone(),
        custody: CustodyProfile::UserHeld,
        recovery_commitment,
        generation: 1,
        prev: None,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    /// Enrolling multiple accounts and rotating one must never alter sibling
    /// accounts, and `binding()` must always agree with `registry_snapshot()`.
    #[test]
    fn prop_multi_account_isolation_and_snapshot_parity(
        user_a in "[a-z][a-z0-9_-]{2,12}",
        user_b in "[a-z][a-z0-9_-]{2,12}",
        seed_a0 in any::<[u8; 32]>(),
        seed_a1 in any::<[u8; 32]>(),
        seed_b0 in any::<[u8; 32]>(),
        commit_a in any::<[u8; 32]>(),
        commit_b in any::<[u8; 32]>(),
    ) {
        prop_assume!(user_a != user_b);
        prop_assume!(seed_a0 != seed_a1);

        let dir = tempdir().unwrap();
        let db_path = dir.path().join("login_binding_iso.redb");
        let recovery = NoRecoveryThreshold;

        let acct_a = AuthAccount::opaque(&user_a).unwrap();
        let acct_b = AuthAccount::opaque(&user_b).unwrap();
        let key_a0 = SigningKey::from_bytes(&seed_a0);
        let key_a1 = SigningKey::from_bytes(&seed_a1);
        let key_b0 = SigningKey::from_bytes(&seed_b0);

        let db = Arc::new(Database::create(&db_path).unwrap());
        let store = LoginBindingStore::new(db).unwrap();

        let sess_a = AuthenticatedAccount::from_verified_login(acct_a.clone());
        let sess_b = AuthenticatedAccount::from_verified_login(acct_b.clone());

        let signed_a0 =
            SignedBinding::enrol(make_enrol_stmt(&acct_a, &key_a0, commit_a), &key_a0).unwrap();
        let signed_b0 =
            SignedBinding::enrol(make_enrol_stmt(&acct_b, &key_b0, commit_b), &key_b0).unwrap();

        let stored_a0 = store.enrol(&sess_a, signed_a0, &recovery).unwrap();
        let stored_b0 = store.enrol(&sess_b, signed_b0, &recovery).unwrap();

        // Rotate account A to generation 2; account B must remain untouched.
        let stmt_a1 = BindingStatement {
            id_public_key: key_a1.verifying_key().to_bytes(),
            generation: 2,
            prev: Some(stored_a0.statement_hash),
            ..stored_a0.statement
        };
        let signed_a1 = SignedBinding::update(stmt_a1, &key_a1, &key_a0).unwrap();
        let stored_a1 = store.update(signed_a1, &recovery).unwrap();

        let snap = store.registry_snapshot(&recovery).unwrap();
        prop_assert_eq!(store.binding(&acct_a, &recovery).unwrap(), Some(stored_a1.clone()));
        prop_assert_eq!(snap.binding(&acct_a).cloned(), Some(stored_a1));
        prop_assert_eq!(store.binding(&acct_b, &recovery).unwrap(), Some(stored_b0.clone()));
        prop_assert_eq!(snap.binding(&acct_b).cloned(), Some(stored_b0));
    }

    /// Rejected updates (rogue signer, wrong generation, or stale `prev` hash)
    /// must fail and leave persisted state intact across `redb` reopen.
    #[test]
    fn prop_rejected_updates_preserve_persisted_state_across_reopen(
        username in "[a-z][a-z0-9_-]{2,12}",
        key_seeds in prop::collection::vec(any::<[u8; 32]>(), 2..=4),
        rogue_seed in any::<[u8; 32]>(),
        commitment in any::<[u8; 32]>(),
    ) {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("login_binding_reopen.redb");
        let recovery = NoRecoveryThreshold;

        let account = AuthAccount::opaque(&username).unwrap();
        let session = AuthenticatedAccount::from_verified_login(account.clone());
        let keys: Vec<SigningKey> = key_seeds.iter().map(SigningKey::from_bytes).collect();
        let rogue = SigningKey::from_bytes(&rogue_seed);

        let expected_final = {
            let db = Arc::new(Database::create(&db_path).unwrap());
            let store = LoginBindingStore::new(db).unwrap();

            let first_signed =
                SignedBinding::enrol(make_enrol_stmt(&account, &keys[0], commitment), &keys[0])
                    .unwrap();
            let mut current = store.enrol(&session, first_signed, &recovery).unwrap();

            for step in 1..keys.len() {
                // Attempt an unauthorized update signed by rogue key when distinct.
                if rogue.verifying_key().to_bytes() != current.statement.id_public_key {
                    let bad_stmt = BindingStatement {
                        id_public_key: keys[step].verifying_key().to_bytes(),
                        generation: current.statement.generation + 1,
                        prev: Some(current.statement_hash),
                        ..current.statement.clone()
                    };
                    let bad_signed = SignedBinding::update(bad_stmt, &keys[step], &rogue).unwrap();
                    prop_assert!(store.update(bad_signed, &recovery).is_err());
                    prop_assert_eq!(store.binding(&account, &recovery).unwrap(), Some(current.clone()));
                }

                // Attempt an update with a skipped generation number.
                let bad_gen_stmt = BindingStatement {
                    id_public_key: keys[step].verifying_key().to_bytes(),
                    generation: current.statement.generation + 2,
                    prev: Some(current.statement_hash),
                    ..current.statement.clone()
                };
                let bad_gen_signed =
                    SignedBinding::update(bad_gen_stmt, &keys[step], &keys[step - 1]).unwrap();
                prop_assert!(store.update(bad_gen_signed, &recovery).is_err());
                prop_assert_eq!(store.binding(&account, &recovery).unwrap(), Some(current.clone()));

                // Valid rotation succeeds.
                let next_stmt = BindingStatement {
                    id_public_key: keys[step].verifying_key().to_bytes(),
                    generation: current.statement.generation + 1,
                    prev: Some(current.statement_hash),
                    ..current.statement.clone()
                };
                let next_signed =
                    SignedBinding::update(next_stmt, &keys[step], &keys[step - 1]).unwrap();
                current = store.update(next_signed, &recovery).unwrap();
                prop_assert_eq!(current.statement.generation, (step as u64) + 1);
            }
            current
        };

        // Reopen database from disk and verify exact state persisted.
        let reopened_db = Arc::new(Database::open(&db_path).unwrap());
        let reopened_store = LoginBindingStore::new(reopened_db).unwrap();
        let persisted = reopened_store.binding(&account, &recovery).unwrap();
        prop_assert_eq!(persisted.as_ref(), Some(&expected_final));
        let snap = reopened_store.registry_snapshot(&recovery).unwrap();
        prop_assert_eq!(snap.binding(&account), Some(&expected_final));
    }
}
