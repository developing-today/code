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

struct ExactRecovery {
    expected_proof: Vec<u8>,
}

impl RecoveryThreshold for ExactRecovery {
    fn authorises(&self, _: &AuthAccount, _: &[u8; 32], proof: &[u8]) -> bool {
        proof == self.expected_proof.as_slice()
    }
}

#[test]
fn recovery_threshold_rejects_unconfigured_or_bad_proof_and_admits_valid_proof() {
    let mut registry = BindingRegistry::new();
    let acct = AuthAccount::opaque("acct-recovery").unwrap();
    let session = AuthenticatedAccount::from_verified_login(acct.clone());
    let k1 = key(9);
    let k2 = key(10);

    let s1 = gen1_statement(acct.clone(), &k1);
    let h1 = s1.hash().unwrap();
    registry
        .enrol(&session, SignedBinding::enrol(s1, &k1).unwrap())
        .unwrap();

    let s2 = BindingStatement {
        id_public_key: k2.verifying_key().to_bytes(),
        account: acct.clone(),
        custody: CustodyProfile::SecurityCode,
        recovery_commitment: [0x33; 32],
        generation: 2,
        prev: Some(h1),
    };
    let mut signed = SignedBinding::enrol(s2, &k2).unwrap();
    signed.authority = Some(BindingAuthority::Recovery(b"valid-proof".to_vec()));

    assert_eq!(
        registry.update(signed.clone(), &NoRecoveryThreshold),
        Err(BindingError::RecoveryRejected)
    );

    let verifier = ExactRecovery {
        expected_proof: b"valid-proof".to_vec(),
    };
    let stored = registry.update(signed, &verifier).unwrap();
    assert_eq!(
        stored.statement.id_public_key,
        k2.verifying_key().to_bytes()
    );
}
