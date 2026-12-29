#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::query_ceiling::{CeilingAttenuateError, CeilingQueryCap, CeilingServeError};
use id_core::freshness::Frontier as FreshnessFrontier;
use id_core::signed_envelope::LogicalGraphId;

#[test]
fn ceiling_query_cap_expiry_boundary_is_inclusive() {
    let cap = CeilingQueryCap {
        graph: LogicalGraphId::new([1u8; 32]),
        query_digest: [2u8; 32],
        ceiling: FreshnessFrontier::default(),
        expires_at: 2_000,
    };
    assert!(!cap.is_expired(1_999));
    assert!(cap.is_expired(2_000));
    assert!(cap.admits(&FreshnessFrontier::default()));
}

#[test]
fn ceiling_attenuation_rejects_later_expiry_and_allows_equal_ceiling() {
    let cap = CeilingQueryCap {
        graph: LogicalGraphId::new([3u8; 32]),
        query_digest: [4u8; 32],
        ceiling: FreshnessFrontier::default(),
        expires_at: 1_000,
    };

    let narrowed = cap
        .attenuate(900, FreshnessFrontier::default())
        .expect("earlier expiry with equal ceiling succeeds");
    assert_eq!(narrowed.expires_at, 900);

    assert_eq!(
        cap.attenuate(1_500, FreshnessFrontier::default()),
        Err(CeilingAttenuateError::LaterExpiry {
            cap_expires_at: 1_000,
            requested: 1_500,
        })
    );
}

#[test]
fn ceiling_serve_error_classes_are_distinct() {
    let classes = [
        CeilingServeError::Expired.class(),
        CeilingServeError::DigestMismatch.class(),
        CeilingServeError::AboveCeiling.class(),
        CeilingServeError::IncomparableFrontier.class(),
    ];
    for (i, a) in classes.iter().enumerate() {
        assert!(!a.is_empty());
        for b in &classes[i + 1..] {
            assert_ne!(a, b);
        }
    }
}
