#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::abuse::{AbuseEvaluator, AbusePolicy, BucketLimits, RefusalReason};

#[test]
fn check_bytes_distinguishes_depletion_from_permanent_oversize() {
    let policy = AbusePolicy {
        authorized: BucketLimits {
            frames_per_sec: 10,
            frame_burst: 10,
            bytes_per_sec: 100,
            byte_burst: 200,
        },
        pre_authorization: BucketLimits {
            frames_per_sec: 10,
            frame_burst: 10,
            bytes_per_sec: 100,
            byte_burst: 200,
        },
        max_connections_per_peer: 4,
    };
    let mut eval = AbuseEvaluator::new(policy, [0u8; 32]);
    let peer = [8u8; 32];

    // Exceeding burst capacity is permanent RequestTooLarge.
    let too_big = eval.check_bytes(peer, true, 201, 1_000).unwrap_err();
    assert_eq!(too_big.reason, RefusalReason::RequestTooLarge);
    assert_eq!(too_big.retry_after_ms, None);

    // Consume full burst, then next byte is temporary BudgetExhausted.
    assert!(eval.check_bytes(peer, true, 200, 1_000).is_ok());
    let depleted = eval.check_bytes(peer, true, 50, 1_000).unwrap_err();
    assert_eq!(depleted.reason, RefusalReason::BudgetExhausted);
    assert!(depleted.retry_after_ms.is_some());

    // After 500 ms at 100 B/s, 50 bytes refilled.
    assert!(eval.check_bytes(peer, true, 50, 1_500).is_ok());
}
