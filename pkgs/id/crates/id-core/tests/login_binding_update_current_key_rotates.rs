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
fn current_key_update_rotates_key_and_rejects_wrong_or_missing_authority() {
    let mut registry = BindingRegistry::new();
    let acct = AuthAccount::opaque("acct-rotate").unwrap();
    let session = AuthenticatedAccount::from_verified_login(acct.clone());
    let k1 = key(6);
    let k2 = key(7);
    let k_wrong = key(8);

    let s1 = gen1_statement(acct.clone(), &k1);
    let h1 = s1.hash().unwrap();
    registry
        .enrol(&session, SignedBinding::enrol(s1, &k1).unwrap())
        .unwrap();

    let s2 = BindingStatement {
        id_public_key: k2.verifying_key().to_bytes(),
        account: acct.clone(),
        custody: CustodyProfile::UserHeld,
        recovery_commitment: [0x22; 32],
        generation: 2,
        prev: Some(h1),
    };

    let no_auth = SignedBinding::enrol(s2.clone(), &k2).unwrap();
    assert_eq!(
        registry.update(no_auth, &NoRecoveryThreshold),
        Err(BindingError::MissingAuthority)
    );

    let wrong_auth = SignedBinding::update(s2.clone(), &k2, &k_wrong).unwrap();
    assert_eq!(
        registry.update(wrong_auth, &NoRecoveryThreshold),
        Err(BindingError::WrongAuthorityKey)
    );

    let ok_update = SignedBinding::update(s2, &k2, &k1).unwrap();
    let stored = registry.update(ok_update, &NoRecoveryThreshold).unwrap();
    assert_eq!(stored.statement.generation, 2);
    assert_eq!(
        registry.bound_key(&acct),
        Some(k2.verifying_key().to_bytes())
    );
}
