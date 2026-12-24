#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::abuse::{AbuseEvaluator, AbusePolicy, RefusalReason};

#[test]
fn connection_cap_enforced_per_peer_and_released_on_close() {
    let mut policy = AbusePolicy::default();
    policy.max_connections_per_peer = 2;
    let mut eval = AbuseEvaluator::new(policy, [0u8; 32]);
    let p1 = [1u8; 32];
    let p2 = [2u8; 32];

    let c1 = eval.open_connection(p1, 100).unwrap();
    let c2 = eval.open_connection(p1, 100).unwrap();
    assert_ne!(c1, c2);

    let refused = eval.open_connection(p1, 100).unwrap_err();
    assert_eq!(refused.reason, RefusalReason::RateLimited);

    // Another peer is unaffected.
    assert!(eval.open_connection(p2, 100).is_ok());

    // Closing one connection frees a slot and yields a fresh ConnectionId.
    eval.close_connection(&p1, c1);
    let c3 = eval.open_connection(p1, 100).unwrap();
    assert_ne!(c3, c1);
    assert_ne!(c3, c2);
}
