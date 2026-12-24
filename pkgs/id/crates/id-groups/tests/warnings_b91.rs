#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_groups::groups::warnings::{
    CHURN_CLEAR, CHURN_THRESHOLD, CHURN_WINDOW_SECS, Evaluator, Observation, SIZE_THRESHOLDS,
    Warning, size_tier,
};
use p2panda_core::Hash;

#[test]
fn size_tier_maps_all_threshold_boundaries() {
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
fn server_provisioned_groups_never_emit_warnings() {
    let mut evaluator = Evaluator::default();
    let group = Hash::digest(b"server-provisioned-b91");
    let readds = [100_u64, 200, 300, 400, 500];
    let obs = Observation {
        group,
        client_made: false,
        members: 2_000,
        readds: &readds,
    };
    assert!(evaluator.observe(&obs, 600).is_empty());
}

#[test]
fn client_made_group_emits_size_and_churn_warnings_with_messages() {
    let mut evaluator = Evaluator::default();
    let group = Hash::digest(b"client-made-b91");
    let now = CHURN_WINDOW_SECS + 1_000;
    let readds = [now - 10, now - 20, now - 30, now - 40];
    assert_eq!(readds.len(), CHURN_THRESHOLD);
    assert!(CHURN_CLEAR < CHURN_THRESHOLD);

    let obs = Observation {
        group,
        client_made: true,
        members: 130,
        readds: &readds,
    };
    let warnings = evaluator.observe(&obs, now);
    assert!(warnings.contains(&Warning::Size {
        threshold: 128,
        members: 130,
    }));
    assert!(warnings.contains(&Warning::Churn {
        readds: CHURN_THRESHOLD,
    }));
    for warning in &warnings {
        assert!(!warning.message().is_empty());
    }
    // Re-observing the same state does not duplicate warnings.
    assert!(evaluator.observe(&obs, now + 1).is_empty());
}
