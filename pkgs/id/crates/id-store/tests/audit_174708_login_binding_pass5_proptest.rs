//! Pass-5 property-based audit tests for `id_store::login_binding`
//! (Refs #13710).
//!
//! Covers:
//! - Empty-store initialization, multi-generation key rotation persistence
//!   across `redb::Database` close/reopen, and `binding()` vs
//!   `registry_snapshot()` parity.
//! - Fail-closed rejection of duplicate enrolments and mismatched
//!   `AuthenticatedAccount` sessions without mutating persisted state.
//! - Fail-closed rejection of rogue-signer and stale-`prev` updates leaving
//!   persisted state intact across database reopen.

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

    /// Fresh stores start empty, multi-generation key rotation chains persist
    /// across `redb::Database` reopen, and `binding()` matches
    /// `registry_snapshot()` at every step.
    #[test]
    fn prop_empty_store_and_multi_step_rotation_persistence_across_reopen(
        username in "[a-z][a-z0-9_-]{2,12}",
        key_seeds in prop::collection::vec(any::<[u8; 32]>(), 2..=4),
        commitment in any::<[u8; 32]>(),
    ) {
        let dir = tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let db_path = dir.path().join("login_binding_rot.redb");
        let recovery = NoRecoveryThreshold;
        let acct = AuthAccount::opaque(&username)
            .map_err(|err| TestCaseError::fail(format!("AuthAccount::opaque failed: {err:?}")))?;

        let final_stored = {
            let db = Arc::new(
                Database::create(&db_path)
                    .map_err(|err| TestCaseError::fail(format!("Database::create failed: {err}")))?,
            );
            let store = LoginBindingStore::new(db)
                .map_err(|err| TestCaseError::fail(format!("LoginBindingStore::new failed: {err}")))?;

            let initial = store
                .binding(&acct, &recovery)
                .map_err(|err| TestCaseError::fail(format!("initial binding failed: {err}")))?;
            prop_assert!(initial.is_none());

            let key0 = SigningKey::from_bytes(&key_seeds[0]);
            let sess = AuthenticatedAccount::from_verified_login(acct.clone());
            let signed0 = SignedBinding::enrol(make_enrol_stmt(&acct, &key0, commitment), &key0)
                .map_err(|err| TestCaseError::fail(format!("SignedBinding::enrol failed: {err:?}")))?;
            let mut current = store
                .enrol(&sess, signed0, &recovery)
                .map_err(|err| TestCaseError::fail(format!("store.enrol failed: {err}")))?;
            let mut prev_key = key0;

            for (step_idx, seed) in key_seeds.iter().enumerate().skip(1) {
                let next_key = SigningKey::from_bytes(seed);
                let next_gen = u64::try_from(step_idx + 1)
                    .map_err(|_| TestCaseError::fail("generation overflow"))?;
                let stmt = BindingStatement {
                    id_public_key: next_key.verifying_key().to_bytes(),
                    generation: next_gen,
                    prev: Some(current.statement_hash),
                    ..current.statement.clone()
                };
                let signed = SignedBinding::update(stmt, &next_key, &prev_key)
                    .map_err(|err| TestCaseError::fail(format!("SignedBinding::update failed: {err:?}")))?;
                current = store
                    .update(signed, &recovery)
                    .map_err(|err| TestCaseError::fail(format!("store.update failed: {err}")))?;
                prev_key = next_key;
            }
            current
        };

        // Reopen database and verify persisted state matches both binding() and snapshot.
        let reopened_db = Arc::new(
            Database::open(&db_path)
                .map_err(|err| TestCaseError::fail(format!("Database::open failed: {err}")))?,
        );
        let reopened = LoginBindingStore::new(reopened_db)
            .map_err(|err| TestCaseError::fail(format!("reopen LoginBindingStore failed: {err}")))?;
        let read_back = reopened
            .binding(&acct, &recovery)
            .map_err(|err| TestCaseError::fail(format!("reopened binding failed: {err}")))?;
        let snap = reopened
            .registry_snapshot(&recovery)
            .map_err(|err| TestCaseError::fail(format!("reopened snapshot failed: {err}")))?;

        prop_assert_eq!(read_back.as_ref(), Some(&final_stored));
        prop_assert_eq!(snap.binding(&acct), Some(&final_stored));
    }

    /// Duplicate enrolments and mismatched authenticated sessions are rejected
    /// without mutating persisted bindings.
    #[test]
    fn prop_duplicate_enrol_and_wrong_session_rejected_without_mutation(
        user_a in "[a-z][a-z0-9_-]{2,12}",
        user_b in "[a-z][a-z0-9_-]{2,12}",
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        commit_a in any::<[u8; 32]>(),
        commit_b in any::<[u8; 32]>(),
    ) {
        prop_assume!(user_a != user_b);
        prop_assume!(seed_a != seed_b);

        let dir = tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let db_path = dir.path().join("login_binding_dup.redb");
        let recovery = NoRecoveryThreshold;

        let acct_a = AuthAccount::opaque(&user_a)
            .map_err(|err| TestCaseError::fail(format!("opaque A failed: {err:?}")))?;
        let acct_b = AuthAccount::opaque(&user_b)
            .map_err(|err| TestCaseError::fail(format!("opaque B failed: {err:?}")))?;
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);

        let db = Arc::new(
            Database::create(&db_path)
                .map_err(|err| TestCaseError::fail(format!("Database::create failed: {err}")))?,
        );
        let store = LoginBindingStore::new(db)
            .map_err(|err| TestCaseError::fail(format!("LoginBindingStore::new failed: {err}")))?;

        let sess_a = AuthenticatedAccount::from_verified_login(acct_a.clone());
        let sess_b = AuthenticatedAccount::from_verified_login(acct_b.clone());

        // Enrolling account B under account A's session must fail and leave B absent.
        let signed_b = SignedBinding::enrol(make_enrol_stmt(&acct_b, &key_b, commit_b), &key_b)
            .map_err(|err| TestCaseError::fail(format!("enrol B failed: {err:?}")))?;
        prop_assert!(store.enrol(&sess_a, signed_b, &recovery).is_err());
        let b_after_mismatch = store
            .binding(&acct_b, &recovery)
            .map_err(|err| TestCaseError::fail(format!("binding B failed: {err}")))?;
        prop_assert!(b_after_mismatch.is_none());

        // Valid enrolment for A succeeds; duplicate enrolment for A fails without mutation.
        let signed_a1 = SignedBinding::enrol(make_enrol_stmt(&acct_a, &key_a, commit_a), &key_a)
            .map_err(|err| TestCaseError::fail(format!("enrol A1 failed: {err:?}")))?;
        let stored_a = store
            .enrol(&sess_a, signed_a1, &recovery)
            .map_err(|err| TestCaseError::fail(format!("store.enrol A failed: {err}")))?;

        let signed_a2 = SignedBinding::enrol(make_enrol_stmt(&acct_a, &key_b, commit_b), &key_b)
            .map_err(|err| TestCaseError::fail(format!("enrol A2 failed: {err:?}")))?;
        prop_assert!(store.enrol(&sess_a, signed_a2, &recovery).is_err());

        // Also reject enrolling A under B's session.
        let signed_a3 = SignedBinding::enrol(make_enrol_stmt(&acct_a, &key_a, commit_a), &key_a)
            .map_err(|err| TestCaseError::fail(format!("enrol A3 failed: {err:?}")))?;
        prop_assert!(store.enrol(&sess_b, signed_a3, &recovery).is_err());

        let current_a = store
            .binding(&acct_a, &recovery)
            .map_err(|err| TestCaseError::fail(format!("binding A failed: {err}")))?;
        prop_assert_eq!(current_a, Some(stored_a));
    }

    /// Updates signed by a rogue key or carrying a wrong `prev` hash fail
    /// closed and leave persisted state untouched before and after reopen.
    #[test]
    fn prop_rogue_signer_and_stale_prev_update_fail_closed(
        username in "[a-z][a-z0-9_-]{2,12}",
        seed_0 in any::<[u8; 32]>(),
        seed_1 in any::<[u8; 32]>(),
        rogue_seed in any::<[u8; 32]>(),
        commitment in any::<[u8; 32]>(),
        bad_prev in any::<[u8; 32]>(),
    ) {
        prop_assume!(seed_0 != seed_1);
        prop_assume!(rogue_seed != seed_0);

        let dir = tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let db_path = dir.path().join("login_binding_failclosed.redb");
        let recovery = NoRecoveryThreshold;
        let acct = AuthAccount::opaque(&username)
            .map_err(|err| TestCaseError::fail(format!("opaque failed: {err:?}")))?;
        let key_0 = SigningKey::from_bytes(&seed_0);
        let key_1 = SigningKey::from_bytes(&seed_1);
        let rogue_key = SigningKey::from_bytes(&rogue_seed);

        let enrolled = {
            let db = Arc::new(
                Database::create(&db_path)
                    .map_err(|err| TestCaseError::fail(format!("Database::create failed: {err}")))?,
            );
            let store = LoginBindingStore::new(db)
                .map_err(|err| TestCaseError::fail(format!("LoginBindingStore::new failed: {err}")))?;
            let sess = AuthenticatedAccount::from_verified_login(acct.clone());
            let signed0 = SignedBinding::enrol(make_enrol_stmt(&acct, &key_0, commitment), &key_0)
                .map_err(|err| TestCaseError::fail(format!("enrol failed: {err:?}")))?;
            let stored0 = store
                .enrol(&sess, signed0, &recovery)
                .map_err(|err| TestCaseError::fail(format!("store.enrol failed: {err}")))?;

            // Rogue-signer update must fail.
            let rogue_stmt = BindingStatement {
                id_public_key: key_1.verifying_key().to_bytes(),
                generation: 2,
                prev: Some(stored0.statement_hash),
                ..stored0.statement.clone()
            };
            let rogue_signed = SignedBinding::update(rogue_stmt, &key_1, &rogue_key)
                .map_err(|err| TestCaseError::fail(format!("rogue update build failed: {err:?}")))?;
            prop_assert!(store.update(rogue_signed, &recovery).is_err());

            // Wrong prev hash update must fail.
            prop_assume!(bad_prev != stored0.statement_hash);
            let stale_stmt = BindingStatement {
                id_public_key: key_1.verifying_key().to_bytes(),
                generation: 2,
                prev: Some(bad_prev),
                ..stored0.statement.clone()
            };
            let stale_signed = SignedBinding::update(stale_stmt, &key_1, &key_0)
                .map_err(|err| TestCaseError::fail(format!("stale update build failed: {err:?}")))?;
            prop_assert!(store.update(stale_signed, &recovery).is_err());

            stored0
        };

        let reopened_db = Arc::new(
            Database::open(&db_path)
                .map_err(|err| TestCaseError::fail(format!("Database::open failed: {err}")))?,
        );
        let reopened = LoginBindingStore::new(reopened_db)
            .map_err(|err| TestCaseError::fail(format!("reopen store failed: {err}")))?;
        let read_back = reopened
            .binding(&acct, &recovery)
            .map_err(|err| TestCaseError::fail(format!("reopened binding failed: {err}")))?;
        prop_assert_eq!(read_back, Some(enrolled));
    }
}
