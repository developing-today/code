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
fn challenge_expiry_and_wrong_signer_consume_nonce() {
    let mut registry = BindingRegistry::new();
    let acct = AuthAccount::opaque("acct-exp").unwrap();
    let session = AuthenticatedAccount::from_verified_login(acct.clone());
    let sk = key(16);
    let wrong_sk = key(17);
    registry
        .enrol(
            &session,
            SignedBinding::enrol(gen1_statement(acct.clone(), &sk), &sk).unwrap(),
        )
        .unwrap();

    let mut issuer = ChallengeIssuer::new("https://rp.example", 30).unwrap();
    let c1 = issuer
        .issue(&registry, &acct, ChallengePurpose::PasswordReplacement, 500)
        .unwrap();
    let r1 = c1.sign(&sk).unwrap();
    assert_eq!(
        issuer.verify(&registry, &r1, 530),
        Err(BindingError::Expired)
    );
    assert_eq!(issuer.outstanding(), 0);

    let c2 = issuer
        .issue(&registry, &acct, ChallengePurpose::LoginAcceptance, 600)
        .unwrap();
    let bad_r2 = c2.sign(&wrong_sk).unwrap();
    assert_eq!(
        issuer.verify(&registry, &bad_r2, 605),
        Err(BindingError::BadSignature { which: "challenge" })
    );
    let good_r2 = c2.sign(&sk).unwrap();
    assert_eq!(
        issuer.verify(&registry, &good_r2, 606),
        Err(BindingError::UnknownChallenge)
    );
}
