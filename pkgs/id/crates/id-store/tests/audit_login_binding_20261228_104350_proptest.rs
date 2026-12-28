//! Property-based audit tests for `id_store::login_binding` (#13710).
//!
//! Covers non-redundant `LoginBindingStore` invariants:
//! - Recovery-threshold update persistence across reopen and replay-verifier sensitivity.
//! - Session-mismatch enrolment rejection and invalid-update rollback (wrong `prev`,
//!   wrong `generation`, wrong signing key) preserving persisted state.
//! - Corrupt persisted history-blob rejection across all read/write methods without panics.
//! - Round-trip persistence of all `CustodyProfile` variants and both OPAQUE and OIDC accounts.
//! - Stale-key replay rejection after multi-step rotation and reopen.

use std::sync::Arc;

use ed25519_dalek::SigningKey;
use id_core::login_binding::{
    AuthAccount, AuthenticatedAccount, BindingAuthority, BindingStatement, CustodyProfile,
    NoRecoveryThreshold, RecoveryThreshold, SignedBinding,
};
use id_store::login_binding::LoginBindingStore;
use proptest::prelude::*;
use redb::{Database, TableDefinition};
use tempfile::tempdir;

const HISTORY: TableDefinition<'static, &'static str, &'static [u8]> =
    TableDefinition::new("login_binding_history_v1");
const HISTORY_KEY: &str = "accepted-operations";

#[derive(Clone, Debug)]
struct ProofMatchRecovery {
    expected_proof: Vec<u8>,
}

impl RecoveryThreshold for ProofMatchRecovery {
    fn authorises(&self, _: &AuthAccount, _: &[u8; 32], proof: &[u8]) -> bool {
        proof == self.expected_proof.as_slice()
    }
}

fn arb_handle() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,18}"
}

fn arb_custody() -> impl Strategy<Value = CustodyProfile> {
    prop_oneof![
        Just(CustodyProfile::ServiceHeld),
        Just(CustodyProfile::UserHeld),
        Just(CustodyProfile::SecurityCode),
        Just(CustodyProfile::PseudoLogin),
    ]
}

fn arb_seed() -> impl Strategy<Value = [u8; 32]> {
    any::<[u8; 32]>()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn recovery_threshold_update_persists_and_replay_enforces_verifier(
        handle in arb_handle(),
        seed0 in arb_seed(),
        seed1 in arb_seed(),
        commitment in arb_seed(),
        proof in prop::collection::vec(any::<u8>(), 4..=24),
        custody in arb_custody(),
    ) {
        prop_assume!(seed0 != seed1);
        let Ok(dir) = tempdir() else {
            return Err(TestCaseError::fail("tempdir failed"));
        };
        let db_path = dir.path().join("recovery.redb");
        let Ok(db) = Database::create(&db_path).map(Arc::new) else {
            return Err(TestCaseError::fail("Database::create failed"));
        };
        let Ok(store) = LoginBindingStore::new(db.clone()) else {
            return Err(TestCaseError::fail("LoginBindingStore::new failed"));
        };

        let key0 = SigningKey::from_bytes(&seed0);
        let key1 = SigningKey::from_bytes(&seed1);
        let Ok(account) = AuthAccount::opaque(&handle) else {
            return Err(TestCaseError::fail("opaque account failed"));
        };
        let session = AuthenticatedAccount::from_verified_login(account.clone());
        let stmt0 = BindingStatement {
            id_public_key: key0.verifying_key().to_bytes(),
            account: account.clone(),
            custody,
            recovery_commitment: commitment,
            generation: 1,
            prev: None,
        };
        let Ok(signed0) = SignedBinding::enrol(stmt0, &key0) else {
            return Err(TestCaseError::fail("SignedBinding::enrol failed"));
        };

        let recovery = ProofMatchRecovery {
            expected_proof: proof.clone(),
        };
        let Ok(first) = store.enrol(&session, signed0, &recovery) else {
            return Err(TestCaseError::fail("store.enrol failed"));
        };

        let next_stmt = BindingStatement {
            id_public_key: key1.verifying_key().to_bytes(),
            generation: 2,
            prev: Some(first.statement_hash),
            ..first.statement
        };
        let Ok(mut recovery_update) = SignedBinding::enrol(next_stmt, &key1) else {
            return Err(TestCaseError::fail("SignedBinding::enrol for recovery failed"));
        };
        recovery_update.authority = Some(BindingAuthority::Recovery(proof.clone()));

        // A rejecting verifier cannot admit the recovery update.
        prop_assert!(store.update(recovery_update.clone(), &NoRecoveryThreshold).is_err());

        // The approving verifier admits and persists it.
        let Ok(updated) = store.update(recovery_update, &recovery) else {
            return Err(TestCaseError::fail("store.update under recovery failed"));
        };
        prop_assert_eq!(updated.statement.generation, 2);
        prop_assert_eq!(updated.statement.id_public_key, key1.verifying_key().to_bytes());

        drop(store);
        drop(db);

        let Ok(reopened_db) = Database::open(&db_path).map(Arc::new) else {
            return Err(TestCaseError::fail("Database::open failed"));
        };
        let Ok(reopened) = LoginBindingStore::new(reopened_db) else {
            return Err(TestCaseError::fail("reopen LoginBindingStore failed"));
        };

        // Replay under the approving verifier restores generation 2.
        let Ok(Some(restored)) = reopened.binding(&account, &recovery) else {
            return Err(TestCaseError::fail("binding under approving recovery failed"));
        };
        prop_assert_eq!(restored.statement.generation, 2);
        prop_assert_eq!(restored.statement.id_public_key, key1.verifying_key().to_bytes());

        let Ok(snapshot) = reopened.registry_snapshot(&recovery) else {
            return Err(TestCaseError::fail("registry_snapshot under approving recovery failed"));
        };
        prop_assert_eq!(snapshot.binding(&account), Some(&restored));

        // Replay under NoRecoveryThreshold rejects the history containing a recovery update.
        prop_assert!(reopened.binding(&account, &NoRecoveryThreshold).is_err());
        prop_assert!(reopened.registry_snapshot(&NoRecoveryThreshold).is_err());
    }

    #[test]
    fn session_mismatch_and_invalid_update_leave_persisted_state_unchanged(
        handle_a in arb_handle(),
        handle_b in arb_handle(),
        seed0 in arb_seed(),
        seed1 in arb_seed(),
        wrong_prev in arb_seed(),
        commitment in arb_seed(),
    ) {
        prop_assume!(handle_a != handle_b);
        prop_assume!(seed0 != seed1);
        let Ok(dir) = tempdir() else {
            return Err(TestCaseError::fail("tempdir failed"));
        };
        let db_path = dir.path().join("rollback.redb");
        let Ok(db) = Database::create(&db_path).map(Arc::new) else {
            return Err(TestCaseError::fail("Database::create failed"));
        };
        let Ok(store) = LoginBindingStore::new(db.clone()) else {
            return Err(TestCaseError::fail("LoginBindingStore::new failed"));
        };

        let recovery = NoRecoveryThreshold;
        let key0 = SigningKey::from_bytes(&seed0);
        let key1 = SigningKey::from_bytes(&seed1);
        let Ok(account_a) = AuthAccount::opaque(&handle_a) else {
            return Err(TestCaseError::fail("account_a failed"));
        };
        let Ok(account_b) = AuthAccount::opaque(&handle_b) else {
            return Err(TestCaseError::fail("account_b failed"));
        };
        let session_a = AuthenticatedAccount::from_verified_login(account_a.clone());
        let session_b = AuthenticatedAccount::from_verified_login(account_b);

        let stmt0 = BindingStatement {
            id_public_key: key0.verifying_key().to_bytes(),
            account: account_a.clone(),
            custody: CustodyProfile::UserHeld,
            recovery_commitment: commitment,
            generation: 1,
            prev: None,
        };
        let Ok(signed0) = SignedBinding::enrol(stmt0, &key0) else {
            return Err(TestCaseError::fail("SignedBinding::enrol failed"));
        };

        // Enrolling account_a under account_b's authenticated session must fail.
        prop_assert!(store.enrol(&session_b, signed0.clone(), &recovery).is_err());
        let Ok(before_enrol) = store.binding(&account_a, &recovery) else {
            return Err(TestCaseError::fail("binding check failed"));
        };
        prop_assert!(before_enrol.is_none());

        // Valid enrolment succeeds.
        let Ok(enrolled) = store.enrol(&session_a, signed0, &recovery) else {
            return Err(TestCaseError::fail("valid enrol failed"));
        };

        // Invalid update 1: wrong prev hash (if randomly equal, flip first byte).
        let mut bad_prev = wrong_prev;
        if bad_prev == enrolled.statement_hash {
            bad_prev[0] ^= 0xff;
        }
        let bad_prev_stmt = BindingStatement {
            id_public_key: key1.verifying_key().to_bytes(),
            generation: 2,
            prev: Some(bad_prev),
            ..enrolled.statement.clone()
        };
        if let Ok(bad_prev_signed) = SignedBinding::update(bad_prev_stmt, &key1, &key0) {
            prop_assert!(store.update(bad_prev_signed, &recovery).is_err());
        }

        // Invalid update 2: skipped generation (3 instead of 2).
        let bad_gen_stmt = BindingStatement {
            id_public_key: key1.verifying_key().to_bytes(),
            generation: 3,
            prev: Some(enrolled.statement_hash),
            ..enrolled.statement.clone()
        };
        if let Ok(bad_gen_signed) = SignedBinding::update(bad_gen_stmt, &key1, &key0) {
            prop_assert!(store.update(bad_gen_signed, &recovery).is_err());
        }

        // Invalid update 3: signed by non-current key1 instead of key0.
        let bad_auth_stmt = BindingStatement {
            id_public_key: key1.verifying_key().to_bytes(),
            generation: 2,
            prev: Some(enrolled.statement_hash),
            ..enrolled.statement.clone()
        };
        if let Ok(bad_auth_signed) = SignedBinding::update(bad_auth_stmt, &key1, &key1) {
            prop_assert!(store.update(bad_auth_signed, &recovery).is_err());
        }

        drop(store);
        drop(db);

        // Reopen confirms original generation-1 binding is untouched.
        let Ok(reopened_db) = Database::open(&db_path).map(Arc::new) else {
            return Err(TestCaseError::fail("Database::open failed"));
        };
        let Ok(reopened) = LoginBindingStore::new(reopened_db) else {
            return Err(TestCaseError::fail("reopen failed"));
        };
        let Ok(Some(after)) = reopened.binding(&account_a, &recovery) else {
            return Err(TestCaseError::fail("binding after rejected updates failed"));
        };
        prop_assert_eq!(after, enrolled);
    }

    #[test]
    fn corrupt_history_blob_is_rejected_without_panic(
        handle in arb_handle(),
        seed in arb_seed(),
        garbage in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        let Ok(dir) = tempdir() else {
            return Err(TestCaseError::fail("tempdir failed"));
        };
        let db_path = dir.path().join("corrupt.redb");
        let Ok(db) = Database::create(&db_path).map(Arc::new) else {
            return Err(TestCaseError::fail("Database::create failed"));
        };
        let Ok(store) = LoginBindingStore::new(db.clone()) else {
            return Err(TestCaseError::fail("LoginBindingStore::new failed"));
        };

        // Write invalid CBOR/history bytes directly into the history table.
        let mut corrupt_payload = vec![0xff, 0xfe, 0xfd];
        corrupt_payload.extend_from_slice(&garbage);
        let Ok(tx) = db.begin_write() else {
            return Err(TestCaseError::fail("begin_write failed"));
        };
        {
            let Ok(mut table) = tx.open_table(HISTORY) else {
                return Err(TestCaseError::fail("open_table failed"));
            };
            if table.insert(HISTORY_KEY, corrupt_payload.as_slice()).is_err() {
                return Err(TestCaseError::fail("corrupt insert failed"));
            }
        }
        if tx.commit().is_err() {
            return Err(TestCaseError::fail("corrupt commit failed"));
        }

        let recovery = NoRecoveryThreshold;
        let key = SigningKey::from_bytes(&seed);
        let Ok(account) = AuthAccount::opaque(&handle) else {
            return Err(TestCaseError::fail("opaque account failed"));
        };
        let session = AuthenticatedAccount::from_verified_login(account.clone());
        let stmt = BindingStatement {
            id_public_key: key.verifying_key().to_bytes(),
            account: account.clone(),
            custody: CustodyProfile::UserHeld,
            recovery_commitment: [0; 32],
            generation: 1,
            prev: None,
        };
        let Ok(signed) = SignedBinding::enrol(stmt, &key) else {
            return Err(TestCaseError::fail("SignedBinding::enrol failed"));
        };

        prop_assert!(store.binding(&account, &recovery).is_err());
        prop_assert!(store.registry_snapshot(&recovery).is_err());
        prop_assert!(store.enrol(&session, signed.clone(), &recovery).is_err());
        prop_assert!(store.update(signed, &recovery).is_err());
    }

    #[test]
    fn all_custody_profiles_and_oidc_accounts_roundtrip_across_reopen(
        subject in arb_handle(),
        seed_oidc in arb_seed(),
        seed_opaque in arb_seed(),
        custody_oidc in arb_custody(),
        custody_opaque in arb_custody(),
        commitment in arb_seed(),
    ) {
        let Ok(dir) = tempdir() else {
            return Err(TestCaseError::fail("tempdir failed"));
        };
        let db_path = dir.path().join("profiles.redb");
        let Ok(db) = Database::create(&db_path).map(Arc::new) else {
            return Err(TestCaseError::fail("Database::create failed"));
        };
        let Ok(store) = LoginBindingStore::new(db.clone()) else {
            return Err(TestCaseError::fail("LoginBindingStore::new failed"));
        };

        let recovery = NoRecoveryThreshold;
        let key_oidc = SigningKey::from_bytes(&seed_oidc);
        let key_opaque = SigningKey::from_bytes(&seed_opaque);

        let Ok(oidc_acct) = AuthAccount::oidc("https://issuer.example.test", &subject) else {
            return Err(TestCaseError::fail("oidc account failed"));
        };
        let Ok(opaque_acct) = AuthAccount::opaque(&subject) else {
            return Err(TestCaseError::fail("opaque account failed"));
        };

        let stmt_oidc = BindingStatement {
            id_public_key: key_oidc.verifying_key().to_bytes(),
            account: oidc_acct.clone(),
            custody: custody_oidc,
            recovery_commitment: commitment,
            generation: 1,
            prev: None,
        };
        let stmt_opaque = BindingStatement {
            id_public_key: key_opaque.verifying_key().to_bytes(),
            account: opaque_acct.clone(),
            custody: custody_opaque,
            recovery_commitment: commitment,
            generation: 1,
            prev: None,
        };

        let Ok(signed_oidc) = SignedBinding::enrol(stmt_oidc, &key_oidc) else {
            return Err(TestCaseError::fail("enrol oidc sign failed"));
        };
        let Ok(signed_opaque) = SignedBinding::enrol(stmt_opaque, &key_opaque) else {
            return Err(TestCaseError::fail("enrol opaque sign failed"));
        };

        let Ok(stored_oidc) = store.enrol(
            &AuthenticatedAccount::from_verified_login(oidc_acct.clone()),
            signed_oidc,
            &recovery,
        ) else {
            return Err(TestCaseError::fail("store.enrol oidc failed"));
        };
        let Ok(stored_opaque) = store.enrol(
            &AuthenticatedAccount::from_verified_login(opaque_acct.clone()),
            signed_opaque,
            &recovery,
        ) else {
            return Err(TestCaseError::fail("store.enrol opaque failed"));
        };

        drop(store);
        drop(db);

        let Ok(reopened_db) = Database::open(&db_path).map(Arc::new) else {
            return Err(TestCaseError::fail("Database::open failed"));
        };
        let Ok(reopened) = LoginBindingStore::new(reopened_db) else {
            return Err(TestCaseError::fail("reopen failed"));
        };

        let Ok(got_oidc) = reopened.binding(&oidc_acct, &recovery) else {
            return Err(TestCaseError::fail("get oidc failed"));
        };
        let Ok(got_opaque) = reopened.binding(&opaque_acct, &recovery) else {
            return Err(TestCaseError::fail("get opaque failed"));
        };
        prop_assert_eq!(got_oidc, Some(stored_oidc));
        prop_assert_eq!(got_opaque, Some(stored_opaque));
    }

    #[test]
    fn stale_key_replay_after_rotation_is_rejected_across_reopen(
        handle in arb_handle(),
        seed0 in arb_seed(),
        seed1 in arb_seed(),
        seed2 in arb_seed(),
        seed3 in arb_seed(),
    ) {
        prop_assume!(seed0 != seed1 && seed1 != seed2 && seed0 != seed2 && seed2 != seed3);
        let Ok(dir) = tempdir() else {
            return Err(TestCaseError::fail("tempdir failed"));
        };
        let db_path = dir.path().join("stale_key.redb");
        let Ok(db) = Database::create(&db_path).map(Arc::new) else {
            return Err(TestCaseError::fail("Database::create failed"));
        };
        let Ok(store) = LoginBindingStore::new(db.clone()) else {
            return Err(TestCaseError::fail("LoginBindingStore::new failed"));
        };

        let recovery = NoRecoveryThreshold;
        let k0 = SigningKey::from_bytes(&seed0);
        let k1 = SigningKey::from_bytes(&seed1);
        let k2 = SigningKey::from_bytes(&seed2);
        let k3 = SigningKey::from_bytes(&seed3);

        let Ok(account) = AuthAccount::opaque(&handle) else {
            return Err(TestCaseError::fail("opaque account failed"));
        };
        let session = AuthenticatedAccount::from_verified_login(account.clone());

        let s1 = BindingStatement {
            id_public_key: k0.verifying_key().to_bytes(),
            account: account.clone(),
            custody: CustodyProfile::UserHeld,
            recovery_commitment: [1; 32],
            generation: 1,
            prev: None,
        };
        let Ok(signed1) = SignedBinding::enrol(s1, &k0) else {
            return Err(TestCaseError::fail("enrol sign failed"));
        };
        let Ok(b1) = store.enrol(&session, signed1, &recovery) else {
            return Err(TestCaseError::fail("enrol failed"));
        };

        let s2 = BindingStatement {
            id_public_key: k1.verifying_key().to_bytes(),
            generation: 2,
            prev: Some(b1.statement_hash),
            ..b1.statement
        };
        let Ok(signed2) = SignedBinding::update(s2, &k1, &k0) else {
            return Err(TestCaseError::fail("update2 sign failed"));
        };
        let Ok(b2) = store.update(signed2, &recovery) else {
            return Err(TestCaseError::fail("update2 failed"));
        };

        let s3 = BindingStatement {
            id_public_key: k2.verifying_key().to_bytes(),
            generation: 3,
            prev: Some(b2.statement_hash),
            ..b2.statement
        };
        let Ok(signed3) = SignedBinding::update(s3, &k2, &k1) else {
            return Err(TestCaseError::fail("update3 sign failed"));
        };
        let Ok(b3) = store.update(signed3, &recovery) else {
            return Err(TestCaseError::fail("update3 failed"));
        };

        drop(store);
        drop(db);

        let Ok(reopened_db) = Database::open(&db_path).map(Arc::new) else {
            return Err(TestCaseError::fail("Database::open failed"));
        };
        let Ok(reopened) = LoginBindingStore::new(reopened_db) else {
            return Err(TestCaseError::fail("reopen failed"));
        };

        // Attempt to rotate to k3 using stale k0 or k1 must fail.
        let s4 = BindingStatement {
            id_public_key: k3.verifying_key().to_bytes(),
            generation: 4,
            prev: Some(b3.statement_hash),
            ..b3.statement.clone()
        };
        if let Ok(stale0) = SignedBinding::update(s4.clone(), &k3, &k0) {
            prop_assert!(reopened.update(stale0, &recovery).is_err());
        }
        if let Ok(stale1) = SignedBinding::update(s4, &k3, &k1) {
            prop_assert!(reopened.update(stale1, &recovery).is_err());
        }

        let Ok(Some(final_binding)) = reopened.binding(&account, &recovery) else {
            return Err(TestCaseError::fail("final binding failed"));
        };
        prop_assert_eq!(final_binding, b3);
    }
}
