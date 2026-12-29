#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::abuse::{AbuseEvaluator, AbusePolicy, BucketLimits};
use id_core::frames::charge_frame;

#[test]
fn charge_frame_admits_within_burst_and_refuses_when_exhausted() {
    let policy = AbusePolicy {
        authorized: BucketLimits {
            frames_per_sec: 1,
            frame_burst: 2,
            bytes_per_sec: 64,
            byte_burst: 64,
        },
        ..AbusePolicy::default()
    };
    let mut abuse = AbuseEvaluator::new(policy, [1u8; 32]);
    let endpoint = [2u8; 32];

    charge_frame(&mut abuse, endpoint, true, 10, 0).unwrap();
    charge_frame(&mut abuse, endpoint, true, 20, 0).unwrap();

    let snap = abuse.counters().snapshot();
    assert_eq!(snap.len(), 1);
    assert_eq!(snap[0].1.frames, 2);
    assert_eq!(snap[0].1.bytes, 30);

    let err = charge_frame(&mut abuse, endpoint, true, 1, 0).unwrap_err();
    assert!(err.0.retry_after_ms.is_some());
}
