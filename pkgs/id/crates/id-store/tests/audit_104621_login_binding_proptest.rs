//! Property-based audit tests for `id_store::login_binding` (slice 104621).
//!
//! Validates multi-account enrolment, multi-generation key rotation, durable
//! persistence across `redb::Database` close/reopen, snapshot-vs-point-read
//! equivalence, and rollback invariance on rejected mutations.
//!
//! Refs #13710, #5885, #4405, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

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

fn make_enrol_stmt(account: &AuthAccount, key: &SigningKey) -> BindingStatement {
    BindingStatement {
        id_public_key: key.verifying_key().to_bytes(),
        account: account.clone(),
        custody: CustodyProfile::UserHeld,
        recovery_commitment: [11u8; 32],
        generation: 1,
        prev: None,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn multi_generation_rotation_survives_reopen_and_matches_snapshot(
        acct_a in "[a-z][a-z0-9_-]{2,10}",
        acct_b in "[a-z][a-z0-9_-]{2,10}",
        key_seeds in prop::collection::vec(prop::array::uniform32(any::<u8>()), 2..=5),
        rogue_seed in prop::array::uniform32(any::<u8>()),
    ) {
        prop_assume!(acct_a != acct_b);
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("bindings.redb");
        let recovery = NoRecoveryThreshold;

        let account_a = AuthAccount::opaque(&acct_a).unwrap();
        let account_b = AuthAccount::opaque(&acct_b).unwrap();
        let keys: Vec<SigningKey> = key_seeds.iter().map(SigningKey::from_bytes).collect();
        let rogue_key = SigningKey::from_bytes(&rogue_seed);

        let final_stored = {
            let db = Arc::new(Database::create(&db_path).unwrap());
            let store = LoginBindingStore::new(Arc::clone(&db)).unwrap();

            // Initially both accounts are unbound.
            prop_assert_eq!(store.binding(&account_a, &recovery).unwrap(), None);
            prop_assert_eq!(store.binding(&account_b, &recovery).unwrap(), None);

            // Enrol account_a with keys[0].
            let session_a = AuthenticatedAccount::from_verified_login(account_a.clone());
            let enrol_signed =
                SignedBinding::enrol(make_enrol_stmt(&account_a, &keys[0]), &keys[0]).unwrap();
            let mut current = store.enrol(&session_a, enrol_signed, &recovery).unwrap();
            prop_assert_eq!(current.statement.generation, 1);

            // Duplicate enrol fails and preserves current binding.
            let dup_signed =
                SignedBinding::enrol(make_enrol_stmt(&account_a, &rogue_key), &rogue_key).unwrap();
            prop_assert!(store.enrol(&session_a, dup_signed, &recovery).is_err());
            prop_assert_eq!(store.binding(&account_a, &recovery).unwrap(), Some(current.clone()));

            // Rotate through keys[1..] sequentially.
            for (idx, next_key) in keys.iter().enumerate().skip(1) {
                let prev_key = &keys[idx - 1];
                let next_gen = (idx as u64) + 1;
                let next_stmt = BindingStatement {
                    id_public_key: next_key.verifying_key().to_bytes(),
                    generation: next_gen,
                    prev: Some(current.statement_hash),
                    ..current.statement.clone()
                };

                // Update signed by wrong current key fails (when rogue != prev_key).
                if rogue_key.verifying_key() != prev_key.verifying_key() {
                    let bad_update =
                        SignedBinding::update(next_stmt.clone(), next_key, &rogue_key).unwrap();
                    prop_assert!(store.update(bad_update, &recovery).is_err());
                    prop_assert_eq!(
                        store.binding(&account_a, &recovery).unwrap(),
                        Some(current.clone())
                    );
                }

                let good_update = SignedBinding::update(next_stmt, next_key, prev_key).unwrap();
                current = store.update(good_update, &recovery).unwrap();
                prop_assert_eq!(current.statement.generation, next_gen);
            }

            // Snapshot must match point reads for both bound and unbound accounts.
            let snap = store.registry_snapshot(&recovery).unwrap();
            prop_assert_eq!(snap.binding(&account_a), Some(&current));
            prop_assert_eq!(snap.binding(&account_b), None);
            current
        };

        // Reopen database from disk and verify exact durability.
        let reopened_db = Arc::new(Database::open(&db_path).unwrap());
        let reopened = LoginBindingStore::new(reopened_db).unwrap();
        prop_assert_eq!(
            reopened.binding(&account_a, &recovery).unwrap(),
            Some(final_stored.clone())
        );
        prop_assert_eq!(reopened.binding(&account_b, &recovery).unwrap(), None);
        let reopened_snap = reopened.registry_snapshot(&recovery).unwrap();
        prop_assert_eq!(reopened_snap.binding(&account_a), Some(&final_stored));
    }
}
