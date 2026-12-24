#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for `id_groups::groups::warnings` (Refs #10192).

use id_groups::groups::log::hash_from_hex;
use id_groups::groups::warnings::{
    CHURN_CLEAR, CHURN_THRESHOLD, CHURN_WINDOW_SECS, Evaluator, Observation, SIZE_THRESHOLDS,
    Warning, size_tier,
};

fn sample_group_hash() -> p2panda_core::Hash {
    hash_from_hex("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
        .expect("valid hash")
}

#[test]
fn size_tier_maps_each_threshold_band() {
    assert_eq!(SIZE_THRESHOLDS, [96, 128, 1_000]);
    assert_eq!(size_tier(0), 0);
    assert_eq!(size_tier(95), 0);
    assert_eq!(size_tier(96), 96);
    assert_eq!(size_tier(128), 128);
    assert_eq!(size_tier(1_000), 1_000);
}

#[test]
fn evaluator_emits_size_and_churn_warnings_for_client_made_groups() {
    let mut eval = Evaluator::default();
    let group = sample_group_hash();
    let now = 1_700_100_000_u64;
    let readds = [now - 10, now - 20, now - 30, now - 40];
    assert_eq!(readds.len(), CHURN_THRESHOLD);

    let warnings = eval.observe(
        &Observation {
            group,
            client_made: true,
            members: 100,
            readds: &readds,
        },
        now,
    );
    assert!(warnings.contains(&Warning::Size {
        threshold: 96,
        members: 100,
    }));
    assert!(warnings.contains(&Warning::Churn { readds: 4 }));
    for w in &warnings {
        assert!(!w.message().is_empty());
    }
}

#[test]
fn evaluator_ignores_server_provisioned_groups_and_respects_window() {
    let mut eval = Evaluator::default();
    let group = sample_group_hash();
    let now = 1_700_100_000_u64;
    let old_readds = [
        now - CHURN_WINDOW_SECS - 1,
        now - CHURN_WINDOW_SECS - 2,
        now - CHURN_WINDOW_SECS - 3,
        now - CHURN_WINDOW_SECS - 4,
    ];
    let ignored = eval.observe(
        &Observation {
            group,
            client_made: false,
            members: 1_500,
            readds: &old_readds,
        },
        now,
    );
    assert!(ignored.is_empty());
    assert!(CHURN_CLEAR < CHURN_THRESHOLD);
}
