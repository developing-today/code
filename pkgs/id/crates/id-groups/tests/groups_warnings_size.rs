#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_groups::groups::warnings::{Evaluator, Observation, SIZE_THRESHOLDS, Warning, size_tier};
use p2panda_core::Hash;

#[test]
fn size_tier_and_thresholds_match_contract() {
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
fn evaluator_warns_once_per_threshold_and_keeps_high_water_mark() {
    let mut eval = Evaluator::default();
    let group = Hash::from_bytes([1u8; 32]);

    assert!(
        eval.observe(
            &Observation {
                group,
                client_made: true,
                members: 95,
                readds: &[],
            },
            1_000,
        )
        .is_empty()
    );

    let w1 = eval.observe(
        &Observation {
            group,
            client_made: true,
            members: 96,
            readds: &[],
        },
        1_001,
    );
    assert_eq!(
        w1,
        vec![Warning::Size {
            threshold: 96,
            members: 96,
        }]
    );

    assert!(
        eval.observe(
            &Observation {
                group,
                client_made: true,
                members: 50,
                readds: &[],
            },
            1_002,
        )
        .is_empty()
    );
    assert!(
        eval.observe(
            &Observation {
                group,
                client_made: true,
                members: 100,
                readds: &[],
            },
            1_003,
        )
        .is_empty()
    );

    let w2 = eval.observe(
        &Observation {
            group,
            client_made: true,
            members: 1_200,
            readds: &[],
        },
        1_004,
    );
    assert_eq!(
        w2,
        vec![
            Warning::Size {
                threshold: 128,
                members: 1_200,
            },
            Warning::Size {
                threshold: 1_000,
                members: 1_200,
            },
        ]
    );
}
