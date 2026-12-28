#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Additive integration tests for `id_groups::groups::warnings` threshold
//! monotonicity, churn re-arming hysteresis, and multi-group isolation.

use id_groups::groups::warnings::{
    CHURN_CLEAR, CHURN_THRESHOLD, CHURN_WINDOW_SECS, Evaluator, Observation, SIZE_THRESHOLDS,
    Warning, size_tier,
};
use p2panda_core::Hash;

#[test]
fn size_tier_is_monotone_and_matches_exact_boundaries() {
    assert_eq!(SIZE_THRESHOLDS, [96, 128, 1_000]);
    let mut prev = 0;
    for count in [0, 1, 95, 96, 97, 127, 128, 129, 999, 1_000, 1_001, 10_000] {
        let tier = size_tier(count);
        assert!(tier >= prev, "size_tier must be monotone at {count}");
        assert!(
            tier <= count,
            "size_tier cannot exceed member count {count}"
        );
        prev = tier;
    }
    assert_eq!(size_tier(95), 0);
    assert_eq!(size_tier(96), 96);
    assert_eq!(size_tier(127), 96);
    assert_eq!(size_tier(128), 128);
    assert_eq!(size_tier(999), 128);
    assert_eq!(size_tier(1_000), 1_000);
}

#[test]
fn churn_warning_rearms_only_after_dropping_to_clear_threshold() {
    let mut eval = Evaluator::default();
    let group = Hash::from_bytes([0x42; 32]);
    let t0 = 500_000;

    // Initial burst at CHURN_THRESHOLD fires once.
    let burst1 = [t0 - 30, t0 - 20, t0 - 10, t0];
    assert_eq!(burst1.len(), CHURN_THRESHOLD);
    assert_eq!(
        eval.observe(
            &Observation {
                group,
                client_made: true,
                members: 12,
                readds: &burst1,
            },
            t0,
        ),
        vec![Warning::Churn { readds: 4 }]
    );

    // Staying above CHURN_CLEAR (3 readds) does not re-arm; a follow-up burst stays quiet.
    assert!(
        eval.observe(
            &Observation {
                group,
                client_made: true,
                members: 12,
                readds: &[t0 - 20, t0 - 10, t0],
            },
            t0 + 1,
        )
        .is_empty()
    );
    assert!(
        eval.observe(
            &Observation {
                group,
                client_made: true,
                members: 12,
                readds: &[t0 - 20, t0 - 10, t0, t0 + 2],
            },
            t0 + 2,
        )
        .is_empty()
    );

    // Dropping to CHURN_CLEAR re-arms the evaluator; next burst fires again.
    let quiet = [t0 + 10, t0 + 20];
    assert_eq!(quiet.len(), CHURN_CLEAR);
    assert!(
        eval.observe(
            &Observation {
                group,
                client_made: true,
                members: 12,
                readds: &quiet,
            },
            t0 + 30,
        )
        .is_empty()
    );

    let t1 = t0 + CHURN_WINDOW_SECS + 100;
    let burst2 = [t1 - 40, t1 - 30, t1 - 20, t1 - 10, t1];
    assert_eq!(
        eval.observe(
            &Observation {
                group,
                client_made: true,
                members: 12,
                readds: &burst2,
            },
            t1,
        ),
        vec![Warning::Churn { readds: 5 }]
    );
}

#[test]
fn jumping_past_all_size_thresholds_emits_all_three_in_ascending_order() {
    let mut eval = Evaluator::default();
    let group = Hash::from_bytes([0x99; 32]);
    let warnings = eval.observe(
        &Observation {
            group,
            client_made: true,
            members: 1_500,
            readds: &[],
        },
        10_000,
    );
    assert_eq!(
        warnings,
        vec![
            Warning::Size {
                threshold: 96,
                members: 1_500,
            },
            Warning::Size {
                threshold: 128,
                members: 1_500,
            },
            Warning::Size {
                threshold: 1_000,
                members: 1_500,
            },
        ]
    );
    // Subsequent observation at same or lower count emits nothing.
    assert!(
        eval.observe(
            &Observation {
                group,
                client_made: true,
                members: 1_500,
                readds: &[],
            },
            10_001,
        )
        .is_empty()
    );
}
