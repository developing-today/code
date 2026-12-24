#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::abuse::{AbuseEvaluator, AbusePolicy, BucketLimits, RefusalReason};

#[test]
fn check_frame_and_bytes_is_atomic_and_respects_precedence() {
    let policy = AbusePolicy {
        authorized: BucketLimits {
            frames_per_sec: 1,
            frame_burst: 1,
            bytes_per_sec: 100,
            byte_burst: 100,
        },
        pre_authorization: BucketLimits {
            frames_per_sec: 1,
            frame_burst: 1,
            bytes_per_sec: 100,
            byte_burst: 100,
        },
        max_connections_per_peer: 4,
    };
    let local = [0u8; 32];
    let peer = [5u8; 32];
    let mut eval = AbuseEvaluator::new(policy, local);

    // Oversize byte cost fails without consuming the 1 frame token or incrementing counters.
    assert_eq!(
        eval.check_frame_and_bytes(peer, true, 150, 1_000)
            .unwrap_err()
            .reason,
        RefusalReason::RequestTooLarge
    );
    assert!(eval.counters().get(&local, &peer).is_none());

    // Frame token is still intact for a valid 100-byte frame.
    assert!(eval.check_frame_and_bytes(peer, true, 100, 1_000).is_ok());
    let c = eval.counters().get(&local, &peer).unwrap();
    assert_eq!(c.frames, 1);
    assert_eq!(c.bytes, 100);

    // Both buckets are now empty; frame refusal takes precedence over byte refusal.
    assert_eq!(
        eval.check_frame_and_bytes(peer, true, 50, 1_000)
            .unwrap_err()
            .reason,
        RefusalReason::RateLimited
    );
}
