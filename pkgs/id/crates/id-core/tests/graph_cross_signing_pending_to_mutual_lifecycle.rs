//! Integration tests pinning `id_core::graph::cross_signing::KeyLinks`
//! `Unknown -> Pending -> Mutual` transitions and distinct-challenge isolation.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::graph::cross_signing::{KeyLinks, LinkChallenge, LinkStatus};
use id_core::graph::delegation::{Profile, Scope};
use id_core::hash_profile::ProfileDispatch;

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

#[test]
fn both_keys_signing_same_challenge_reaches_mutual_while_mismatched_stays_pending() {
    let k1 = key(1);
    let k2 = key(2);
    let p1 = k1.verifying_key().to_bytes();
    let p2 = k2.verifying_key().to_bytes();
    let scope = Scope::new(vec![vec![]]).unwrap();
    let dispatch = ProfileDispatch::default();

    let c1 =
        LinkChallenge::new(p1, p2, "same-owner", scope.clone(), b"n1".to_vec(), 2_000).unwrap();
    let c2 = LinkChallenge::new(p1, p2, "same-owner", scope, b"n2".to_vec(), 2_000).unwrap();

    let id1 = c1.id().unwrap();
    let id2 = c2.id().unwrap();
    assert_ne!(id1, id2);

    let mut links = KeyLinks::new();
    assert_eq!(
        links.status(&id1, 1_000, &Profile::INITIAL),
        LinkStatus::Unknown
    );
    assert!(links.challenge(&id1).is_none());

    let env1 = c1.sign("alice", &k1).unwrap();
    let admitted = links.admit_statement(&env1, &dispatch).unwrap();
    assert_eq!(admitted, id1);
    assert_eq!(links.challenge(&id1), Some(&c1));
    assert_eq!(
        links.status(&id1, 1_000, &Profile::INITIAL),
        LinkStatus::Pending { signed_by: p1 }
    );

    // Key 2 signing a different nonce creates a second Pending challenge, not Mutual.
    let env2_other = c2.sign("bob", &k2).unwrap();
    links.admit_statement(&env2_other, &dispatch).unwrap();
    assert_eq!(
        links.status(&id1, 1_000, &Profile::INITIAL),
        LinkStatus::Pending { signed_by: p1 }
    );
    assert_eq!(
        links.status(&id2, 1_000, &Profile::INITIAL),
        LinkStatus::Pending { signed_by: p2 }
    );

    // Key 2 signing c1 completes the mutual link.
    let env2 = c1.sign("bob", &k2).unwrap();
    links.admit_statement(&env2, &dispatch).unwrap();
    assert_eq!(
        links.status(&id1, 1_000, &Profile::INITIAL),
        LinkStatus::Mutual
    );
}
