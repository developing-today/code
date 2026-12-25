#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use ed25519_dalek::SigningKey;
use id_core::login_binding::{
    AuthAccount, AuthenticatedAccount, BindingAuthority, BindingError, BindingRegistry,
    BindingStatement, Challenge, ChallengeIssuer, ChallengePurpose, ChallengeResponse,
    CustodyProfile, MAX_SCOPE_ENTRIES, MAX_TEXT_BYTES, NoRecoveryThreshold, RecoveryThreshold,
    SignedBinding, StoredBinding, VerifiedChallenge,
};

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn gen1_statement(account: AuthAccount, signing_key: &SigningKey) -> BindingStatement {
    BindingStatement {
        id_public_key: signing_key.verifying_key().to_bytes(),
        account,
        custody: CustodyProfile::UserHeld,
        recovery_commitment: [0x11; 32],
        generation: 1,
        prev: None,
    }
}

#[test]
fn update_rejects_unbound_account_and_mismatched_generation_or_prev() {
    let mut registry = BindingRegistry::new();
    let acct = AuthAccount::opaque("acct-seq").unwrap();
    let k1 = key(11);
    let k2 = key(12);

    let unbound_stmt = BindingStatement {
        id_public_key: k2.verifying_key().to_bytes(),
        account: acct.clone(),
        custody: CustodyProfile::UserHeld,
        recovery_commitment: [0x44; 32],
        generation: 2,
        prev: Some([0x99; 32]),
    };
    let unbound_update = SignedBinding::update(unbound_stmt.clone(), &k2, &k1).unwrap();
    assert_eq!(
        registry.update(unbound_update, &NoRecoveryThreshold),
        Err(BindingError::NotBound)
    );

    let session = AuthenticatedAccount::from_verified_login(acct.clone());
    let s1 = gen1_statement(acct.clone(), &k1);
    let h1 = s1.hash().unwrap();
    registry
        .enrol(&session, SignedBinding::enrol(s1, &k1).unwrap())
        .unwrap();

    let wrong_prev = SignedBinding::update(unbound_stmt, &k2, &k1).unwrap();
    assert_eq!(
        registry.update(wrong_prev, &NoRecoveryThreshold),
        Err(BindingError::OutOfSequence)
    );

    let wrong_gen_stmt = BindingStatement {
        id_public_key: k2.verifying_key().to_bytes(),
        account: acct.clone(),
        custody: CustodyProfile::UserHeld,
        recovery_commitment: [0x44; 32],
        generation: 3,
        prev: Some(h1),
    };
    let wrong_gen = SignedBinding::update(wrong_gen_stmt, &k2, &k1).unwrap();
    assert_eq!(
        registry.update(wrong_gen, &NoRecoveryThreshold),
        Err(BindingError::OutOfSequence)
    );
    assert_eq!(
        registry.bound_key(&acct),
        Some(k1.verifying_key().to_bytes())
    );
}
