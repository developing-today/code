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
fn binding_statement_rejects_invalid_generation_and_prev_shapes() {
    let sk = key(2);
    let account = AuthAccount::opaque("acct-shape").unwrap();
    let valid = gen1_statement(account.clone(), &sk);
    let bytes = valid.canonical_bytes().unwrap();
    assert_eq!(BindingStatement::decode(&bytes).unwrap(), valid);
    assert_eq!(valid.hash().unwrap(), valid.hash().unwrap());
    assert!(
        valid
            .signing_preimage()
            .unwrap()
            .starts_with(b"id/login-binding/v1\0")
    );

    let mut gen0 = valid.clone();
    gen0.generation = 0;
    assert!(matches!(
        BindingStatement::decode(&gen0.canonical_bytes().unwrap()),
        Err(BindingError::Field {
            field: "generation",
            ..
        })
    ));

    let mut gen1_with_prev = valid.clone();
    gen1_with_prev.prev = Some([0xaa; 32]);
    assert!(matches!(
        BindingStatement::decode(&gen1_with_prev.canonical_bytes().unwrap()),
        Err(BindingError::Field { field: "prev", .. })
    ));

    let mut gen2_no_prev = valid;
    gen2_no_prev.generation = 2;
    gen2_no_prev.prev = None;
    assert!(matches!(
        BindingStatement::decode(&gen2_no_prev.canonical_bytes().unwrap()),
        Err(BindingError::Field { field: "prev", .. })
    ));
}
