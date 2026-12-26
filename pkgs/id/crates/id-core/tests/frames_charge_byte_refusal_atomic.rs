#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::abuse::{AbuseEvaluator, AbusePolicy, BucketLimits, RefusalReason};
use id_core::frames::charge_frame;

#[test]
fn oversize_byte_refusal_is_atomic_and_preserves_frame_tokens() {
    let policy = AbusePolicy {
        authorized: BucketLimits {
            frames_per_sec: 1,
            frame_burst: 1,
            bytes_per_sec: 4,
            byte_burst: 8,
        },
        ..AbusePolicy::default()
    };
    let mut abuse = AbuseEvaluator::new(policy, [3u8; 32]);
    let endpoint = [4u8; 32];

    let err = charge_frame(&mut abuse, endpoint, true, 9, 0).unwrap_err();
    assert_eq!(err.0.reason, RefusalReason::RequestTooLarge);
    assert_eq!(err.0.retry_after_ms, None);
    assert_eq!(
        abuse.counters().snapshot(),
        [] as [(([u8; 32], [u8; 32]), id_core::abuse::Counters); 0]
    );

    // The single frame token is still available for a within-budget frame.
    charge_frame(&mut abuse, endpoint, true, 8, 0).unwrap();
    let snap = abuse.counters().snapshot();
    assert_eq!(snap.len(), 1);
    assert_eq!(snap[0].1.frames, 1);
    assert_eq!(snap[0].1.bytes, 8);
}
