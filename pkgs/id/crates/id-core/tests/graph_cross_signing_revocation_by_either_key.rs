//! Integration tests pinning `id_core::graph::cross_signing::{sign_link_revocation, KeyLinks::admit_revocation}`
//! for paired keys, third-party rejection, unknown challenge, and Revoked precedence.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::graph::cross_signing::{
    KeyLinks, LinkChallenge, LinkError, LinkStatus, sign_link_revocation,
};
use id_core::graph::delegation::{Profile, Scope};
use id_core::hash_profile::ProfileDispatch;

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

#[test]
fn revocation_requires_known_challenge_and_paired_signer_and_beats_expiry() {
    let k1 = key(21);
    let k2 = key(22);
    let outsider = key(23);
    let scope = Scope::new(vec![vec![]]).unwrap();
    let dispatch = ProfileDispatch::default();

    let c = LinkChallenge::new(
        k1.verifying_key().to_bytes(),
        k2.verifying_key().to_bytes(),
        "same-owner",
        scope,
        b"rev".to_vec(),
        1_000,
    )
    .unwrap();
    let id = c.id().unwrap();

    let mut links = KeyLinks::new();
    // Revoking an unknown challenge fails with UnknownChallenge.
    let rev_unknown = sign_link_revocation(id, "a", &k1).unwrap();
    assert_eq!(
        links.admit_revocation(&rev_unknown, &dispatch),
        Err(LinkError::UnknownChallenge)
    );

    links
        .admit_statement(&c.sign("a", &k1).unwrap(), &dispatch)
        .unwrap();
    links
        .admit_statement(&c.sign("b", &k2).unwrap(), &dispatch)
        .unwrap();

    // Outsider cannot revoke.
    let rev_outsider = sign_link_revocation(id, "stranger", &outsider).unwrap();
    assert_eq!(
        links.admit_revocation(&rev_outsider, &dispatch),
        Err(LinkError::WrongSigner)
    );
    assert_eq!(
        links.status(&id, 500, &Profile::INITIAL),
        LinkStatus::Mutual
    );

    // Second key can revoke, and Revoked takes precedence over Expired.
    let rev_k2 = sign_link_revocation(id, "b", &k2).unwrap();
    assert_eq!(links.admit_revocation(&rev_k2, &dispatch).unwrap(), id);
    assert_eq!(
        links.status(&id, 500, &Profile::INITIAL),
        LinkStatus::Revoked
    );
    assert_eq!(
        links.status(&id, 9_999, &Profile::INITIAL),
        LinkStatus::Revoked
    );
}
