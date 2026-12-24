#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::query_cap::{
    AttenuateError, PathAttenuateError, PathIssueError, QueryCap, QueryPathCap, ServeError,
};
use id_core::graph::cursor::Frontier;
use id_core::signed_envelope::LogicalGraphId;

#[test]
fn query_cap_expiry_and_monotonic_attenuation() {
    let cap = QueryCap {
        graph: LogicalGraphId::new([1u8; 32]),
        query_digest: [2u8; 32],
        frontier_pin: Frontier([3u8; 32]),
        expires_at: 1_000,
    };
    assert!(!cap.is_expired(999));
    assert!(cap.is_expired(1_000));
    assert!(cap.is_expired(1_500));

    let narrowed = cap.attenuate(800).expect("earlier expiry succeeds");
    assert_eq!(narrowed.expires_at, 800);
    assert_eq!(narrowed.query_digest, cap.query_digest);

    assert_eq!(
        cap.attenuate(1_200),
        Err(AttenuateError::LaterExpiry {
            cap_expires_at: 1_000,
            requested: 1_200,
        })
    );
}

#[test]
fn query_path_cap_attenuation_enforces_subset_non_empty_and_expiry() {
    let d1 = [0x10u8; 32];
    let d2 = [0x20u8; 32];
    let d3 = [0x30u8; 32];
    let cap = QueryPathCap {
        graph: LogicalGraphId::new([4u8; 32]),
        query_digests: BTreeSet::from([d1, d2]),
        frontier_pin: Frontier([5u8; 32]),
        expires_at: 500,
    };

    let sub = cap
        .attenuate(BTreeSet::from([d1]), 400)
        .expect("valid subset attenuation");
    assert_eq!(sub.query_digests, BTreeSet::from([d1]));
    assert_eq!(sub.expires_at, 400);

    assert_eq!(
        cap.attenuate(BTreeSet::new(), 400),
        Err(PathAttenuateError::EmptySubset)
    );
    assert_eq!(
        cap.attenuate(BTreeSet::from([d3]), 400),
        Err(PathAttenuateError::NotInSet { digest: d3 })
    );
    assert_eq!(
        cap.attenuate(BTreeSet::from([d1]), 600),
        Err(PathAttenuateError::LaterExpiry {
            cap_expires_at: 500,
            requested: 600,
        })
    );
}

#[test]
fn query_cap_error_classes_and_from_cap_conversion() {
    let single = QueryCap {
        graph: LogicalGraphId::new([9u8; 32]),
        query_digest: [8u8; 32],
        frontier_pin: Frontier([7u8; 32]),
        expires_at: 900,
    };
    let path = QueryPathCap::from_cap(&single);
    assert_eq!(path.query_digests.len(), 1);
    assert!(path.query_digests.contains(&single.query_digest));
    assert!(!PathIssueError::EmptyPathSet.to_string().is_empty());
    assert!(!ServeError::Expired.class().is_empty());
    assert_ne!(ServeError::Expired.class(), ServeError::DigestMismatch.class());
}
