#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]
//! ABI.md drift audit (Run 20270101-093018, base e3eccc0800bc):
//! Pure Rust `id-core` integration test suite for `login_binding` challenge
//! and device enrolment scopes; no `extern "C"`, `#[no_mangle]`, or Roc
//! host/WASM linear-memory FFI surface is exercised or exposed here.
//! Verified against `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` (0 ABI drift; Refs #20792, #20785).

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
fn device_enrolment_challenge_validates_scope_and_binding() {
    let mut registry = BindingRegistry::new();
    let acct = AuthAccount::opaque("acct-dev").unwrap();
    let sk = key(18);
    let dev_key = key(19).verifying_key().to_bytes();

    let mut issuer = ChallengeIssuer::new("https://rp.example", 120).unwrap();
    assert_eq!(
        issuer.issue(&registry, &acct, ChallengePurpose::LoginAcceptance, 100),
        Err(BindingError::NotBound)
    );

    let session = AuthenticatedAccount::from_verified_login(acct.clone());
    registry
        .enrol(
            &session,
            SignedBinding::enrol(gen1_statement(acct.clone(), &sk), &sk).unwrap(),
        )
        .unwrap();

    assert!(matches!(
        issuer.issue(
            &registry,
            &acct,
            ChallengePurpose::DeviceEnrolment {
                device_key: dev_key,
                scope: vec![],
            },
            100,
        ),
        Err(BindingError::Field { field: "scope", .. })
    ));

    let too_many: Vec<String> = (0..=MAX_SCOPE_ENTRIES)
        .map(|i| format!("world:{i}:read"))
        .collect();
    assert!(matches!(
        issuer.issue(
            &registry,
            &acct,
            ChallengePurpose::DeviceEnrolment {
                device_key: dev_key,
                scope: too_many,
            },
            100,
        ),
        Err(BindingError::Field { field: "scope", .. })
    ));

    let ok = issuer
        .issue(
            &registry,
            &acct,
            ChallengePurpose::DeviceEnrolment {
                device_key: dev_key,
                scope: vec!["world:main:read".to_owned()],
            },
            100,
        )
        .unwrap();
    let resp = ok.sign(&sk).unwrap();
    let verified = issuer.verify(&registry, &resp, 150).unwrap();
    assert_eq!(verified.challenge.purpose, ok.purpose);
}
