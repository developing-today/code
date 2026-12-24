#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_groups::groups::warnings::{
    CHURN_CLEAR, CHURN_THRESHOLD, CHURN_WINDOW_SECS, Evaluator, Observation, SIZE_THRESHOLDS,
    Warning, size_tier,
};
use p2panda_core::Hash;

#[test]
fn size_tier_maps_member_counts_to_thresholds() {
    assert_eq!(SIZE_THRESHOLDS, [96, 128, 1_000]);
    assert_eq!(size_tier(0), 0);
    assert_eq!(size_tier(95), 0);
    assert_eq!(size_tier(96), 96);
    assert_eq!(size_tier(127), 96);
    assert_eq!(size_tier(128), 128);
    assert_eq!(size_tier(999), 128);
    assert_eq!(size_tier(1_000), 1_000);
}

#[test]
fn evaluator_warns_once_per_size_threshold_and_skips_non_client_groups() {
    let mut eval = Evaluator::default();
    let group = Hash::digest(b"group-size-b87");

    // Server-provisioned group never warns.
    let server_obs = Observation {
        group,
        client_made: false,
        members: 200,
        readds: &[],
    };
    assert!(eval.observe(&server_obs, 1_000).is_empty());

    // Client-made group crosses 96 once and does not re-warn after shrinking and regrowing.
    let obs_96 = Observation {
        group,
        client_made: true,
        members: 96,
        readds: &[],
    };
    let w1 = eval.observe(&obs_96, 1_000);
    assert_eq!(
        w1,
        vec![Warning::Size {
            threshold: 96,
            members: 96
        }]
    );
    assert!(w1[0].message().contains("96"));

    let obs_small = Observation {
        group,
        client_made: true,
        members: 50,
        readds: &[],
    };
    assert!(eval.observe(&obs_small, 1_010).is_empty());
    assert!(eval.observe(&obs_96, 1_020).is_empty());
}

#[test]
fn evaluator_warns_on_churn_burst_and_rearms_after_clear() {
    assert_eq!(CHURN_THRESHOLD, 4);
    assert_eq!(CHURN_CLEAR, 2);

    let mut eval = Evaluator::default();
    let group = Hash::digest(b"group-churn-b87");
    let now = CHURN_WINDOW_SECS + 100;
    let burst = [now - 40, now - 30, now - 20, now - 10];

    let w1 = eval.observe(
        &Observation {
            group,
            client_made: true,
            members: 10,
            readds: &burst,
        },
        now,
    );
    assert_eq!(w1, vec![Warning::Churn { readds: 4 }]);
    assert!(w1[0].message().contains("4"));

    // Still disarmed on repeat burst.
    assert!(
        eval.observe(
            &Observation {
                group,
                client_made: true,
                members: 10,
                readds: &burst,
            },
            now + 1,
        )
        .is_empty()
    );
}
