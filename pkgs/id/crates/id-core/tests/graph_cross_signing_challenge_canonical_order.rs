//! Integration tests pinning `id_core::graph::cross_signing::LinkChallenge`
//! canonical key ordering, challenge bytes, identity, and round-trip decoding.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::cross_signing::LinkChallenge;
use id_core::graph::delegation::Scope;
use id_core::graph::term::Term;

#[test]
fn key_order_is_canonicalized_and_challenge_roundtrips_through_cbor() {
    let a = [0x10; 32];
    let b = [0x90; 32];
    let scope = Scope::new(vec![vec![Term::typed(1, b"space".to_vec())]]).unwrap();

    let ab = LinkChallenge::new(a, b, "same-owner", scope.clone(), b"nonce-1".to_vec(), 5000)
        .unwrap();
    let ba = LinkChallenge::new(b, a, "same-owner", scope, b"nonce-1".to_vec(), 5000).unwrap();

    assert_eq!(ab, ba);
    assert_eq!(ab.keys(), (&a, &b));
    assert_eq!(ab.challenge_bytes().unwrap(), ba.challenge_bytes().unwrap());
    assert_eq!(ab.id().unwrap(), ba.id().unwrap());

    let bytes = ab.challenge_bytes().unwrap();
    let decoded = LinkChallenge::from_bytes(&bytes).unwrap();
    assert_eq!(decoded, ab);
}
