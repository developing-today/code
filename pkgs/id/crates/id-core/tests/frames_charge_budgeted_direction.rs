#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::abuse::{AbuseEvaluator, AbusePolicy, BucketLimits, Direction};
use id_core::frames::charge_frame_budgeted;

#[test]
fn charge_frame_budgeted_counts_inbound_and_outbound_and_enforces_burst() {
    let policy = AbusePolicy {
        authorized: BucketLimits {
            frames_per_sec: 1,
            frame_burst: 2,
            bytes_per_sec: 100,
            byte_burst: 100,
        },
        ..AbusePolicy::default()
    };
    let mut abuse = AbuseEvaluator::new(policy, [5u8; 32]);
    let endpoint = [6u8; 32];

    charge_frame_budgeted(&mut abuse, endpoint, true, 12, Direction::Inbound, 0).unwrap();
    charge_frame_budgeted(&mut abuse, endpoint, true, 18, Direction::Outbound, 0).unwrap();

    let snap = abuse.counters().snapshot();
    assert_eq!(snap.len(), 1);
    assert_eq!(snap[0].1.frames, 2);
    assert_eq!(snap[0].1.bytes, 30);

    assert!(charge_frame_budgeted(&mut abuse, endpoint, true, 1, Direction::Inbound, 0).is_err());
}
