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
fn enrol_rejects_out_of_sequence_authority_and_tampered_signature() {
    let mut registry = BindingRegistry::new();
    let acct = AuthAccount::opaque("acct-enrol-checks").unwrap();
    let session = AuthenticatedAccount::from_verified_login(acct.clone());
    let sk = key(5);

    let mut bad_sig = SignedBinding::enrol(gen1_statement(acct.clone(), &sk), &sk).unwrap();
    bad_sig.self_signature[0] ^= 0xff;
    assert_eq!(
        registry.enrol(&session, bad_sig),
        Err(BindingError::BadSignature { which: "self" })
    );

    let mut with_auth = SignedBinding::enrol(gen1_statement(acct.clone(), &sk), &sk).unwrap();
    with_auth.authority = Some(BindingAuthority::Recovery(vec![1, 2, 3]));
    assert!(matches!(
        registry.enrol(&session, with_auth),
        Err(BindingError::Field {
            field: "authority",
            ..
        })
    ));

    let mut gen2_stmt = gen1_statement(acct, &sk);
    gen2_stmt.generation = 2;
    gen2_stmt.prev = Some([0x22; 32]);
    let gen2_signed = SignedBinding::enrol(gen2_stmt, &sk).unwrap();
    assert_eq!(
        registry.enrol(&session, gen2_signed),
        Err(BindingError::OutOfSequence)
    );
}
