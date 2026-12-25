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
fn wire_roundtrips_preserve_records_and_reject_mismatched_stored_hash() {
    let mut registry = BindingRegistry::new();
    let acct = AuthAccount::oidc("https://idp.example", "wire-user").unwrap();
    assert_eq!(AuthAccount::from_wire(&acct.to_wire()).unwrap(), acct);

    let sk = key(20);
    let dev_key = key(21).verifying_key().to_bytes();
    let purpose = ChallengePurpose::DeviceEnrolment {
        device_key: dev_key,
        scope: vec!["world:alpha:write".to_owned()],
    };
    assert_eq!(
        ChallengePurpose::from_wire(&purpose.to_wire()).unwrap(),
        purpose
    );

    let signed = SignedBinding::enrol(gen1_statement(acct.clone(), &sk), &sk).unwrap();
    assert_eq!(SignedBinding::from_wire(&signed.to_wire()).unwrap(), signed);

    let session = AuthenticatedAccount::from_verified_login(acct.clone());
    let stored = registry.enrol(&session, signed).unwrap().clone();
    assert_eq!(StoredBinding::from_wire(&stored.to_wire()).unwrap(), stored);

    let mut bad_stored = stored;
    bad_stored.statement_hash[0] ^= 0x01;
    assert!(matches!(
        StoredBinding::from_wire(&bad_stored.to_wire()),
        Err(BindingError::Field {
            field: "statement_hash",
            ..
        })
    ));

    let mut issuer = ChallengeIssuer::new("https://rp.example", 60).unwrap();
    let challenge = issuer.issue(&registry, &acct, purpose, 200).unwrap();
    assert_eq!(
        Challenge::from_wire(&challenge.to_wire()).unwrap(),
        challenge
    );

    let resp = challenge.sign(&sk).unwrap();
    assert_eq!(ChallengeResponse::from_wire(&resp.to_wire()).unwrap(), resp);

    let verified = issuer.verify(&registry, &resp, 210).unwrap();
    assert_eq!(
        VerifiedChallenge::from_wire(&verified.to_wire()).unwrap(),
        verified
    );
}
