#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::graph::delegation::{
    DelegationError, Grant, MAX_NONCE_BYTES, Permission, Permissions, Scope,
};
use id_core::graph::space_binding::SpaceAddress;
use id_core::graph::term::Term;

fn sk(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn sample_grant(grantor: &SigningKey, grantee: &SigningKey) -> Grant {
    Grant {
        space: SpaceAddress::for_key(grantor.verifying_key().to_bytes()).unwrap(),
        grantor_key: grantor.verifying_key().to_bytes(),
        grantee_key: grantee.verifying_key().to_bytes(),
        scope: Scope::new(vec![vec![Term::Typed {
            type_tag: 1,
            bytes: b"docs".to_vec(),
        }]])
        .unwrap(),
        permissions: Permissions::of(&[Permission::Read, Permission::Append]),
        not_before: 1_000,
        expires: 2_000,
        nonce: vec![1, 2, 3, 4],
        predecessor: None,
    }
}

#[test]
fn grant_payload_round_trips_and_rejects_inverted_window_or_bad_nonce() {
    let owner = sk(1);
    let bob = sk(2);
    let mut g = sample_grant(&owner, &bob);
    let bytes = g.payload_bytes().unwrap();
    assert_eq!(Grant::from_payload(&bytes).unwrap(), g);

    // Nonce at exact max length round-trips; empty and max+1 fail on decode.
    g.nonce = vec![0xAA; MAX_NONCE_BYTES];
    assert_eq!(Grant::from_payload(&g.payload_bytes().unwrap()).unwrap(), g);

    g.nonce = Vec::new();
    assert!(matches!(
        Grant::from_payload(&g.payload_bytes().unwrap()),
        Err(DelegationError::Malformed(_))
    ));

    g.nonce = vec![0xAA; MAX_NONCE_BYTES + 1];
    assert!(matches!(
        Grant::from_payload(&g.payload_bytes().unwrap()),
        Err(DelegationError::Malformed(_))
    ));

    g.nonce = vec![1];
    g.not_before = 3_000;
    g.expires = 2_000;
    assert!(matches!(
        Grant::from_payload(&g.payload_bytes().unwrap()),
        Err(DelegationError::Malformed(_))
    ));

    let short = encode_canonical(&Value::Array(vec![Value::UInt(1)])).unwrap();
    assert!(matches!(
        Grant::from_payload(&short),
        Err(DelegationError::Malformed(_))
    ));
}

#[test]
fn grant_sign_rejects_non_grantor_signing_key() {
    let owner = sk(10);
    let bob = sk(11);
    let g = sample_grant(&owner, &bob);
    assert!(g.sign("owner", &owner).is_ok());
    assert_eq!(g.sign("bob", &bob), Err(DelegationError::WrongSigner));
}
