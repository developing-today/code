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
fn enrol_succeeds_once_and_rejects_account_mismatch_or_duplicate() {
    let mut registry = BindingRegistry::new();
    let acct_a = AuthAccount::opaque("acct-a").unwrap();
    let acct_b = AuthAccount::opaque("acct-b").unwrap();
    let sk = key(3);
    let signed = SignedBinding::enrol(gen1_statement(acct_a.clone(), &sk), &sk).unwrap();

    let wrong_session = AuthenticatedAccount::from_verified_login(acct_b);
    assert_eq!(
        registry.enrol(&wrong_session, signed.clone()),
        Err(BindingError::AccountMismatch)
    );
    assert_eq!(registry.bound_key(&acct_a), None);

    let session_a = AuthenticatedAccount::from_verified_login(acct_a.clone());
    let stored = registry.enrol(&session_a, signed.clone()).unwrap();
    assert_eq!(
        stored.statement.id_public_key,
        sk.verifying_key().to_bytes()
    );
    assert_eq!(
        registry.bound_key(&acct_a),
        Some(sk.verifying_key().to_bytes())
    );

    let sk2 = key(4);
    let signed2 = SignedBinding::enrol(gen1_statement(acct_a.clone(), &sk2), &sk2).unwrap();
    assert_eq!(
        registry.enrol(&session_a, signed2),
        Err(BindingError::AlreadyBound)
    );
}
