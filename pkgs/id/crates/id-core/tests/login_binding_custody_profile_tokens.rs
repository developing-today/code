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
fn custody_profile_tokens_round_trip_through_binding_statement() {
    let cases = [
        (CustodyProfile::ServiceHeld, "a-service-held"),
        (CustodyProfile::UserHeld, "b-user-held"),
        (CustodyProfile::SecurityCode, "c-security-code"),
        (CustodyProfile::PseudoLogin, "d-pseudo-login"),
    ];
    let sk = key(1);
    let account = AuthAccount::opaque("acct-custody").unwrap();
    for (profile, expected_token) in cases {
        assert_eq!(profile.token(), expected_token);
        let mut stmt = gen1_statement(account.clone(), &sk);
        stmt.custody = profile;
        let bytes = stmt.canonical_bytes().unwrap();
        let decoded = BindingStatement::decode(&bytes).unwrap();
        assert_eq!(decoded, stmt);
    }
}
