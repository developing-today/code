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
fn auth_account_validation_and_oidc_subject_hashing() {
    let a1 = AuthAccount::oidc("https://idp.example", "sub-123").unwrap();
    let a2 = AuthAccount::oidc("https://idp.example", "sub-123").unwrap();
    let a3 = AuthAccount::oidc("https://other.example", "sub-123").unwrap();
    assert_eq!(a1, a2);
    assert_ne!(a1, a3);

    assert!(matches!(
        AuthAccount::oidc("", "sub"),
        Err(BindingError::Field {
            field: "issuer",
            ..
        })
    ));
    assert!(matches!(
        AuthAccount::oidc("https://idp.example", ""),
        Err(BindingError::Field {
            field: "subject",
            ..
        })
    ));
    let long = "x".repeat(MAX_TEXT_BYTES + 1);
    assert!(matches!(
        AuthAccount::opaque(&long),
        Err(BindingError::Field {
            field: "account_id",
            ..
        })
    ));
    assert!(matches!(
        AuthAccount::opaque(""),
        Err(BindingError::Field {
            field: "account_id",
            ..
        })
    ));
}
