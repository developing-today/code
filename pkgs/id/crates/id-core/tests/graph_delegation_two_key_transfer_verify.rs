#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::graph::delegation::{
    Clock, DelegationError, Profile, Scope, TransferStatement, verify_transfer,
};
use id_core::graph::space_binding::SpaceAddress;
use id_core::hash_profile::ProfileDispatch;

fn sk(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

#[test]
fn transfer_verification_enforces_matching_payload_signers_same_key_and_expiry() {
    let dispatch = ProfileDispatch::default();
    let old_k = sk(1);
    let new_k = sk(2);
    let third_k = sk(3);
    let space = SpaceAddress::for_key(old_k.verifying_key().to_bytes()).unwrap();
    let profile = Profile {
        max_depth: 4,
        clock_skew_secs: 30,
        max_revocation_staleness_secs: 600,
    };
    let clock = Clock {
        verifier_utc: 2_000,
        frontier_age_secs: 0,
    };

    let stmt = TransferStatement {
        space,
        old_key: old_k.verifying_key().to_bytes(),
        new_key: new_k.verifying_key().to_bytes(),
        scope: Scope::new(vec![Vec::new()]).unwrap(),
        nonce: b"tx-1".to_vec(),
        challenge: b"chal-1".to_vec(),
        expires: 2_100,
    };

    assert_eq!(
        stmt.sign_offer("bad", &new_k),
        Err(DelegationError::WrongSigner)
    );
    assert_eq!(
        stmt.sign_acceptance("bad", &old_k),
        Err(DelegationError::WrongSigner)
    );

    let offer = stmt.sign_offer("old", &old_k).unwrap();
    let accept = stmt.sign_acceptance("new", &new_k).unwrap();

    assert_eq!(
        verify_transfer(
            &offer,
            &accept,
            &old_k.verifying_key().to_bytes(),
            clock,
            &profile,
            &dispatch
        )
        .unwrap(),
        stmt
    );

    // Swapping offer/acceptance triggers WrongDomain.
    assert!(matches!(
        verify_transfer(
            &accept,
            &offer,
            &old_k.verifying_key().to_bytes(),
            clock,
            &profile,
            &dispatch
        ),
        Err(DelegationError::WrongDomain(_))
    ));

    // Wrong current controller -> WrongSigner.
    assert_eq!(
        verify_transfer(
            &offer,
            &accept,
            &third_k.verifying_key().to_bytes(),
            clock,
            &profile,
            &dispatch
        ),
        Err(DelegationError::WrongSigner)
    );

    // Different statement bytes -> TransferMismatch.
    let mut other_stmt = stmt.clone();
    other_stmt.challenge = b"chal-2".to_vec();
    let other_accept = other_stmt.sign_acceptance("new", &new_k).unwrap();
    assert_eq!(
        verify_transfer(
            &offer,
            &other_accept,
            &old_k.verifying_key().to_bytes(),
            clock,
            &profile,
            &dispatch
        ),
        Err(DelegationError::TransferMismatch)
    );

    // SameKey rejected.
    let same = TransferStatement {
        new_key: old_k.verifying_key().to_bytes(),
        ..stmt
    };
    let same_offer = same.sign_offer("old", &old_k).unwrap();
    let same_accept = same.sign_acceptance("old", &old_k).unwrap();
    assert_eq!(
        verify_transfer(
            &same_offer,
            &same_accept,
            &old_k.verifying_key().to_bytes(),
            clock,
            &profile,
            &dispatch
        ),
        Err(DelegationError::SameKey)
    );

    // Expired beyond clock skew (2100 + 30 = 2130 ok; 2131 expired).
    assert!(
        verify_transfer(
            &offer,
            &accept,
            &old_k.verifying_key().to_bytes(),
            Clock {
                verifier_utc: 2_130,
                frontier_age_secs: 0,
            },
            &profile,
            &dispatch
        )
        .is_ok()
    );
    assert_eq!(
        verify_transfer(
            &offer,
            &accept,
            &old_k.verifying_key().to_bytes(),
            Clock {
                verifier_utc: 2_131,
                frontier_age_secs: 0,
            },
            &profile,
            &dispatch
        ),
        Err(DelegationError::Expired)
    );
}
