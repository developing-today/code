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
fn history_bytes_round_trips_and_replays_authorizations() {
    let mut registry = BindingRegistry::new();
    let acct = AuthAccount::oidc("https://idp.example", "user-42").unwrap();
    let session = AuthenticatedAccount::from_verified_login(acct.clone());
    let k1 = key(13);
    let k2 = key(14);

    let s1 = gen1_statement(acct.clone(), &k1);
    let h1 = s1.hash().unwrap();
    registry
        .enrol(&session, SignedBinding::enrol(s1, &k1).unwrap())
        .unwrap();

    let s2 = BindingStatement {
        id_public_key: k2.verifying_key().to_bytes(),
        account: acct.clone(),
        custody: CustodyProfile::UserHeld,
        recovery_commitment: [0x55; 32],
        generation: 2,
        prev: Some(h1),
    };
    registry
        .update(
            SignedBinding::update(s2, &k2, &k1).unwrap(),
            &NoRecoveryThreshold,
        )
        .unwrap();

    let encoded = registry.history_bytes().unwrap();
    let restored = BindingRegistry::from_history_bytes(&encoded, &NoRecoveryThreshold).unwrap();
    assert_eq!(restored.binding(&acct), registry.binding(&acct));

    let bad_cbor =
        id_core::canonical_cbor::encode_canonical(&id_core::canonical_cbor::Value::UInt(7))
            .unwrap();
    assert!(matches!(
        BindingRegistry::from_history_bytes(&bad_cbor, &NoRecoveryThreshold),
        Err(BindingError::Field {
            field: "history",
            ..
        })
    ));
}
