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
fn challenge_issue_verify_and_single_use_replay_rejection() {
    assert!(matches!(
        ChallengeIssuer::new("", 60),
        Err(BindingError::Field {
            field: "audience",
            ..
        })
    ));
    assert!(matches!(
        ChallengeIssuer::new("https://rp.example", 0),
        Err(BindingError::Field {
            field: "ttl_secs",
            ..
        })
    ));

    let mut registry = BindingRegistry::new();
    let acct = AuthAccount::opaque("acct-challenge").unwrap();
    let session = AuthenticatedAccount::from_verified_login(acct.clone());
    let sk = key(15);
    registry
        .enrol(
            &session,
            SignedBinding::enrol(gen1_statement(acct.clone(), &sk), &sk).unwrap(),
        )
        .unwrap();

    let mut issuer = ChallengeIssuer::new("https://rp.example", 60).unwrap();
    let challenge = issuer
        .issue(&registry, &acct, ChallengePurpose::LoginAcceptance, 1000)
        .unwrap();
    assert_eq!(issuer.outstanding(), 1);

    let response = challenge.sign(&sk).unwrap();
    let verified = issuer.verify(&registry, &response, 1059).unwrap();
    assert_eq!(verified.signer, sk.verifying_key().to_bytes());
    assert_eq!(verified.challenge, challenge);
    assert_eq!(issuer.outstanding(), 0);

    assert_eq!(
        issuer.verify(&registry, &response, 1059),
        Err(BindingError::UnknownChallenge)
    );
}
