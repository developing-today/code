//! Integration tests pinning `id_core::graph::cross_signing::KeyLinks::status`
//! expiry boundaries with `Profile::clock_skew_secs`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::graph::cross_signing::{KeyLinks, LinkChallenge, LinkStatus};
use id_core::graph::delegation::{Profile, Scope};
use id_core::hash_profile::ProfileDispatch;

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

#[test]
fn expiry_respects_exact_clock_skew_boundary_and_saturates_near_max() {
    let k1 = key(11);
    let k2 = key(12);
    let p1 = k1.verifying_key().to_bytes();
    let p2 = k2.verifying_key().to_bytes();
    let scope = Scope::new(vec![vec![]]).unwrap();
    let dispatch = ProfileDispatch::default();

    let c =
        LinkChallenge::new(p1, p2, "same-owner", scope.clone(), b"exp".to_vec(), 1_000).unwrap();
    let mut links = KeyLinks::new();
    let id = links
        .admit_statement(&c.sign("a", &k1).unwrap(), &dispatch)
        .unwrap();
    links
        .admit_statement(&c.sign("b", &k2).unwrap(), &dispatch)
        .unwrap();

    let profile = Profile {
        clock_skew_secs: 60,
        ..Profile::INITIAL
    };
    assert_eq!(links.status(&id, 1_000, &profile), LinkStatus::Mutual);
    assert_eq!(links.status(&id, 1_060, &profile), LinkStatus::Mutual);
    assert_eq!(links.status(&id, 1_061, &profile), LinkStatus::Expired);

    let max_c = LinkChallenge::new(p1, p2, "same-owner", scope, b"max".to_vec(), u64::MAX).unwrap();
    let max_id = links
        .admit_statement(&max_c.sign("a", &k1).unwrap(), &dispatch)
        .unwrap();
    assert_eq!(
        links.status(&max_id, u64::MAX, &profile),
        LinkStatus::Pending { signed_by: p1 }
    );
}
