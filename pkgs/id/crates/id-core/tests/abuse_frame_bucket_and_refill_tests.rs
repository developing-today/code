#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::abuse::{AbuseEvaluator, AbusePolicy, BucketLimits, RefusalReason};

#[test]
fn check_frame_enforces_burst_refill_and_auth_separation() {
    let policy = AbusePolicy {
        authorized: BucketLimits {
            frames_per_sec: 2,
            frame_burst: 2,
            bytes_per_sec: 1024,
            byte_burst: 4096,
        },
        pre_authorization: BucketLimits {
            frames_per_sec: 1,
            frame_burst: 1,
            bytes_per_sec: 1024,
            byte_burst: 4096,
        },
        max_connections_per_peer: 4,
    };
    let mut eval = AbuseEvaluator::new(policy, [0u8; 32]);
    let peer = [7u8; 32];

    // Pre-auth burst is 1.
    assert!(eval.check_frame(peer, false, 1_000).is_ok());
    let err = eval.check_frame(peer, false, 1_000).unwrap_err();
    assert_eq!(err.reason, RefusalReason::RateLimited);
    assert!(err.retry_after_ms.is_some());

    // Authorized bucket is independent and allows 2.
    assert!(eval.check_frame(peer, true, 1_000).is_ok());
    assert!(eval.check_frame(peer, true, 1_000).is_ok());
    assert_eq!(
        eval.check_frame(peer, true, 1_000).unwrap_err().reason,
        RefusalReason::RateLimited
    );

    // After 500 ms at 2 frames/sec, 1 token has refilled.
    assert!(eval.check_frame(peer, true, 1_500).is_ok());
    assert!(eval.check_frame(peer, true, 1_500).is_err());

    // Zero frame burst is permanent RequestTooLarge.
    let mut zero_policy = policy;
    zero_policy.authorized.frame_burst = 0;
    let mut eval_zero = AbuseEvaluator::new(zero_policy, [0u8; 32]);
    let oversize = eval_zero.check_frame(peer, true, 1_000).unwrap_err();
    assert_eq!(oversize.reason, RefusalReason::RequestTooLarge);
    assert_eq!(oversize.retry_after_ms, None);
}
