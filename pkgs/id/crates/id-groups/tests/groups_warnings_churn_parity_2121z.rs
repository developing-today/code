//! Integration tests for `id-groups` local size/churn warning hysteresis,
//! `GroupStatus` stateless snapshot parity, and `Evaluator` lifecycle controls.
//!
//! Refs #4407, #22363, #25105.

use id_groups::groups::churn::GroupStatus;
use id_groups::groups::warnings::{
    CHURN_CLEAR, CHURN_THRESHOLD, CHURN_WINDOW_SECS, Evaluator, Observation, SIZE_THRESHOLDS,
    Warning, size_tier,
};
use p2panda_core::Hash;

#[test]
fn size_tier_and_threshold_constants_match_boundaries() {
    assert_eq!(SIZE_THRESHOLDS, [96, 128, 1_000]);
    assert_eq!(size_tier(0), 0);
    assert_eq!(size_tier(95), 0);
    assert_eq!(size_tier(96), 96);
    assert_eq!(size_tier(127), 96);
    assert_eq!(size_tier(128), 128);
    assert_eq!(size_tier(999), 128);
    assert_eq!(size_tier(1_000), 1_000);
    assert_eq!(size_tier(5_000), 1_000);
}

#[test]
fn evaluator_high_water_mark_and_forget_group_lifecycle() {
    let mut evaluator = Evaluator::default();
    let group_a = Hash::digest(b"lane-a-2121z-group-a");
    let group_b = Hash::digest(b"lane-a-2121z-group-b");

    assert!(evaluator.is_empty());
    assert_eq!(evaluator.tracked_groups(), 0);
    assert_eq!(evaluator.crossed_thresholds(&group_a), 0);
    assert!(evaluator.is_churn_armed(&group_a));

    let obs_server = Observation {
        group: group_a,
        client_made: false,
        members: 1_500,
        readds: &[10, 11, 12, 13],
    };
    assert!(evaluator.observe(&obs_server, 13).is_empty());
    assert!(evaluator.is_empty());

    let obs_a1 = Observation {
        group: group_a,
        client_made: true,
        members: 128,
        readds: &[],
    };
    let w1 = evaluator.observe(&obs_a1, 100);
    assert_eq!(
        w1,
        vec![
            Warning::Size {
                threshold: 96,
                members: 128,
            },
            Warning::Size {
                threshold: 128,
                members: 128,
            },
        ]
    );
    assert_eq!(evaluator.tracked_groups(), 1);
    assert_eq!(evaluator.crossed_thresholds(&group_a), 2);

    let obs_a_shrink = Observation {
        group: group_a,
        client_made: true,
        members: 90,
        readds: &[],
    };
    assert!(evaluator.observe(&obs_a_shrink, 101).is_empty());

    let obs_a_regrow = Observation {
        group: group_a,
        client_made: true,
        members: 150,
        readds: &[],
    };
    assert!(evaluator.observe(&obs_a_regrow, 102).is_empty());
    assert_eq!(evaluator.crossed_thresholds(&group_a), 2);

    let obs_b = Observation {
        group: group_b,
        client_made: true,
        members: 96,
        readds: &[],
    };
    assert_eq!(
        evaluator.observe(&obs_b, 102),
        vec![Warning::Size {
            threshold: 96,
            members: 96,
        }]
    );
    assert_eq!(evaluator.tracked_groups(), 2);

    assert!(evaluator.forget_group(&group_a));
    assert!(!evaluator.forget_group(&group_a));
    assert_eq!(evaluator.tracked_groups(), 1);
    assert_eq!(evaluator.crossed_thresholds(&group_a), 0);
    assert!(evaluator.is_churn_armed(&group_a));
}

#[test]
fn churn_hysteresis_rearms_only_at_or_below_clear_level() {
    assert_eq!(CHURN_THRESHOLD, 4);
    assert_eq!(CHURN_CLEAR, 2);

    let mut evaluator = Evaluator::default();
    let group = Hash::digest(b"lane-a-2121z-churn-hysteresis");
    let base = 2 * CHURN_WINDOW_SECS;

    let burst = [base - 30, base - 20, base - 10, base];
    let first = evaluator.observe(
        &Observation {
            group,
            client_made: true,
            members: 12,
            readds: &burst,
        },
        base,
    );
    assert_eq!(first, vec![Warning::Churn { readds: 4 }]);
    assert!(!evaluator.is_churn_armed(&group));

    // Drop to 3 in-window (> CHURN_CLEAR): stays disarmed.
    let mid_now = base - 30 + CHURN_WINDOW_SECS;
    assert!(
        evaluator
            .observe(
                &Observation {
                    group,
                    client_made: true,
                    members: 12,
                    readds: &burst,
                },
                mid_now,
            )
            .is_empty()
    );
    assert!(!evaluator.is_churn_armed(&group));

    // Drop to 2 in-window (== CHURN_CLEAR): re-arms.
    let clear_now = base - 20 + CHURN_WINDOW_SECS;
    assert!(
        evaluator
            .observe(
                &Observation {
                    group,
                    client_made: true,
                    members: 12,
                    readds: &burst,
                },
                clear_now,
            )
            .is_empty()
    );
    assert!(evaluator.is_churn_armed(&group));

    // New burst of 4 fires again.
    let burst2 = [clear_now, clear_now + 1, clear_now + 2, clear_now + 3];
    let second = evaluator.observe(
        &Observation {
            group,
            client_made: true,
            members: 12,
            readds: &burst2,
        },
        clear_now + 3,
    );
    assert_eq!(second, vec![Warning::Churn { readds: 4 }]);
    assert!(!evaluator.is_churn_armed(&group));
}

#[test]
fn group_status_snapshot_and_warning_metadata_parity() {
    let now = 5 * CHURN_WINDOW_SECS;
    let at_edge_expired = now - CHURN_WINDOW_SECS;
    let future_ts = now + 10;
    let readds = [
        at_edge_expired,
        now - 100,
        now - 50,
        now - 10,
        now,
        future_ts,
    ];

    let status = GroupStatus::at(1_024, &readds, now);
    assert_eq!(status.members, 1_024);
    assert_eq!(status.tier, 1_000);
    assert_eq!(status.readds, 4);
    assert!(status.churn());

    let warnings = status.warnings();
    assert_eq!(
        warnings,
        vec![
            Warning::Size {
                threshold: 1_000,
                members: 1_024,
            },
            Warning::Churn { readds: 4 },
        ]
    );
    assert_eq!(warnings[0].kind_label(), "size");
    assert!(warnings[0].is_size());
    assert!(!warnings[0].is_churn());
    assert_eq!(warnings[1].kind_label(), "churn");
    assert!(warnings[1].is_churn());
    assert!(!warnings[1].is_size());

    let msg = status.message();
    assert!(msg.is_some());
    if let Some(text) = msg {
        assert!(text.contains("1000 members"));
        assert!(text.contains("4 device re-adds"));
        assert!(text.contains("; "));
    }

    let quiet = GroupStatus::at(10, &[at_edge_expired, future_ts], now);
    assert_eq!(quiet.tier, 0);
    assert_eq!(quiet.readds, 0);
    assert!(!quiet.churn());
    assert!(quiet.warnings().is_empty());
    assert_eq!(quiet.message(), None);
}
