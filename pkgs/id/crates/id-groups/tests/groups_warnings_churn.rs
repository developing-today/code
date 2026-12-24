#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_groups::groups::warnings::{
    CHURN_CLEAR, CHURN_THRESHOLD, CHURN_WINDOW_SECS, Evaluator, Observation, Warning,
};
use p2panda_core::Hash;

#[test]
fn churn_constants_match_contract() {
    assert_eq!(CHURN_WINDOW_SECS, 86_400);
    assert_eq!(CHURN_THRESHOLD, 4);
    assert_eq!(CHURN_CLEAR, 2);
}

#[test]
fn churn_window_excludes_expired_and_future_timestamps() {
    let mut eval = Evaluator::default();
    let group = Hash::from_bytes([2u8; 32]);
    let now = 200_000;
    let readds = [
        now - CHURN_WINDOW_SECS,
        now - CHURN_WINDOW_SECS + 1,
        now - 10,
        now,
        now + 1,
    ];
    let warnings = eval.observe(
        &Observation {
            group,
            client_made: true,
            members: 5,
            readds: &readds,
        },
        now,
    );
    assert!(warnings.is_empty());
}

#[test]
fn churn_disarms_until_count_drops_to_clear_threshold() {
    let mut eval = Evaluator::default();
    let group = Hash::from_bytes([3u8; 32]);
    let now = 100_000;

    let burst = [now - 30, now - 20, now - 10, now];
    assert_eq!(
        eval.observe(
            &Observation {
                group,
                client_made: true,
                members: 10,
                readds: &burst,
            },
            now,
        ),
        vec![Warning::Churn { readds: 4 }]
    );

    assert!(
        eval.observe(
            &Observation {
                group,
                client_made: true,
                members: 10,
                readds: &[now - 20, now - 10, now],
            },
            now + 1,
        )
        .is_empty()
    );
    assert!(
        eval.observe(
            &Observation {
                group,
                client_made: true,
                members: 10,
                readds: &burst,
            },
            now + 2,
        )
        .is_empty()
    );

    assert!(
        eval.observe(
            &Observation {
                group,
                client_made: true,
                members: 10,
                readds: &[now - 10, now],
            },
            now + 3,
        )
        .is_empty()
    );
    assert_eq!(
        eval.observe(
            &Observation {
                group,
                client_made: true,
                members: 10,
                readds: &burst,
            },
            now + 4,
        ),
        vec![Warning::Churn { readds: 4 }]
    );
}
