#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_groups::groups::warnings::{
    CHURN_CLEAR, CHURN_THRESHOLD, CHURN_WINDOW_SECS, Evaluator, Observation, SIZE_THRESHOLDS,
    Warning, size_tier,
};
use p2panda_core::Hash;

fn group_hash(seed: u8) -> Hash {
    Hash::from_bytes([seed; 32])
}

#[test]
fn size_tier_and_monotonic_threshold_warnings_fire_once_per_tier() {
    assert_eq!(size_tier(0), 0);
    assert_eq!(size_tier(SIZE_THRESHOLDS[0]), SIZE_THRESHOLDS[0]);
    assert_eq!(size_tier(SIZE_THRESHOLDS[2]), SIZE_THRESHOLDS[2]);

    let mut eval = Evaluator::default();
    let g = group_hash(1);
    let w1 = eval.observe(
        &Observation {
            group: g,
            client_made: true,
            members: SIZE_THRESHOLDS[1],
            readds: &[],
        },
        1_000,
    );
    assert_eq!(w1.len(), 2);
    assert_eq!(
        w1[0],
        Warning::Size {
            threshold: SIZE_THRESHOLDS[0],
            members: SIZE_THRESHOLDS[1],
        }
    );
    assert!(w1[0].message().contains("members"));

    // Re-observing the same or smaller member count does not re-fire.
    let w2 = eval.observe(
        &Observation {
            group: g,
            client_made: true,
            members: SIZE_THRESHOLDS[0],
            readds: &[],
        },
        2_000,
    );
    assert!(w2.is_empty());
}

#[test]
fn server_provisioned_groups_never_emit_warnings() {
    let mut eval = Evaluator::default();
    let w = eval.observe(
        &Observation {
            group: group_hash(2),
            client_made: false,
            members: 5_000,
            readds: &[100, 101, 102, 103, 104],
        },
        200,
    );
    assert!(w.is_empty());
}

#[test]
fn churn_warning_disarms_until_readds_drop_to_clear_threshold() {
    let mut eval = Evaluator::default();
    let g = group_hash(3);
    let now = 100_000;
    let burst = [now - 10, now - 20, now - 30, now - 40];
    assert_eq!(burst.len(), CHURN_THRESHOLD);

    let first = eval.observe(
        &Observation {
            group: g,
            client_made: true,
            members: 10,
            readds: &burst,
        },
        now,
    );
    assert_eq!(
        first,
        vec![Warning::Churn {
            readds: CHURN_THRESHOLD
        }]
    );

    // Still above CHURN_CLEAR: disarmed, no repeat warning.
    let mid = eval.observe(
        &Observation {
            group: g,
            client_made: true,
            members: 10,
            readds: &burst[..CHURN_CLEAR + 1],
        },
        now + 10,
    );
    assert!(mid.is_empty());

    // After window passes, count drops <= CHURN_CLEAR and re-arms.
    let cleared = eval.observe(
        &Observation {
            group: g,
            client_made: true,
            members: 10,
            readds: &burst,
        },
        now + CHURN_WINDOW_SECS + 100,
    );
    assert!(cleared.is_empty());

    let later = now + CHURN_WINDOW_SECS + 200;
    let burst2 = [later - 1, later - 2, later - 3, later - 4];
    let refired = eval.observe(
        &Observation {
            group: g,
            client_made: true,
            members: 10,
            readds: &burst2,
        },
        later,
    );
    assert_eq!(
        refired,
        vec![Warning::Churn {
            readds: CHURN_THRESHOLD
        }]
    );
}

#[test]
fn churn_counts_the_current_instant_but_not_the_old_boundary() {
    let mut eval = Evaluator::default();
    let now = CHURN_WINDOW_SECS + 100;
    let readds = [
        now - CHURN_WINDOW_SECS,
        now - CHURN_WINDOW_SECS + 2,
        now - 1,
        now,
        now + 1,
    ];
    let observation = Observation {
        group: group_hash(4),
        client_made: true,
        members: 10,
        readds: &readds,
    };

    assert!(eval.observe(&observation, now).is_empty());
    assert_eq!(
        eval.observe(&observation, now + 1),
        vec![Warning::Churn { readds: 4 }]
    );
    assert!(eval.observe(&observation, now + 1).is_empty());
}
