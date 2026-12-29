//! Spec-derived table-driven integration tests for `id_core::graph::live_query_quota`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::live_query::FeedOutcome;
use id_core::graph::live_query_quota::{LiveCharge, LiveQuota, LiveQuotaError, LiveUsage};
use id_core::graph::query::{Query, TermPattern, TriplePattern};
use id_core::graph::query_budget::{BudgetDimension, ExhaustionJournal};
use id_core::graph::term::Term;

fn sample_query() -> Query {
    Query {
        patterns: vec![TriplePattern {
            subject: Some(TermPattern::Exact(Term::Typed {
                type_tag: 1,
                bytes: b"subject".to_vec(),
            })),
            ..TriplePattern::default()
        }],
        projection: Vec::new(),
        limit: None,
        cursor: None,
    }
}

fn outcome(asserted: usize, withdrawn: usize) -> FeedOutcome {
    FeedOutcome {
        head: None,
        asserted,
        withdrawn,
        policy_reset: false,
    }
}

#[test]
fn live_quota_validity_truth_table() {
    let cases: &[(LiveQuota, bool)] = &[
        (
            LiveQuota {
                max_refreshes: 5,
                max_changes: 100,
                window_ms: 1_000,
            },
            true,
        ),
        (
            LiveQuota {
                max_refreshes: 0,
                max_changes: 100,
                window_ms: 1_000,
            },
            false,
        ),
        (
            LiveQuota {
                max_refreshes: 5,
                max_changes: 0,
                window_ms: 1_000,
            },
            false,
        ),
        (
            LiveQuota {
                max_refreshes: 5,
                max_changes: 100,
                window_ms: 0,
            },
            false,
        ),
    ];

    let q = sample_query();
    for &(quota, expected_valid) in cases {
        assert_eq!(quota.is_valid(), expected_valid);
        let res = LiveCharge::new([1; 32], &q, quota, 100);
        if expected_valid {
            assert!(res.is_ok());
        } else {
            assert_eq!(res.unwrap_err(), LiveQuotaError::InvalidQuota);
        }
    }
}

#[test]
fn live_charge_refreshes_changes_pause_and_window_rollover() {
    let q = sample_query();
    let quota = LiveQuota {
        max_refreshes: 2,
        max_changes: 10,
        window_ms: 1_000,
    };
    let mut charge = LiveCharge::new([7; 32], &q, quota, 1_000).unwrap();
    let mut journal = ExhaustionJournal::new();

    assert_eq!(
        charge.usage(),
        LiveUsage {
            refreshes: 0,
            changes: 0
        }
    );
    assert_eq!(charge.admit(1_100), Ok(()));

    // Refresh 1 and 2 stay within quota.
    assert_eq!(
        charge.charge(&outcome(2, 1), 1_100, &mut journal),
        Ok(LiveUsage {
            refreshes: 1,
            changes: 3
        })
    );
    assert_eq!(
        charge.charge(&outcome(1, 2), 1_200, &mut journal),
        Ok(LiveUsage {
            refreshes: 2,
            changes: 6
        })
    );

    // Refresh 3 crosses max_refreshes -> Exhausted(Pages) and pauses until 2_000.
    let err = charge
        .charge(&outcome(1, 0), 1_300, &mut journal)
        .unwrap_err();
    let rec0 = match err {
        LiveQuotaError::Exhausted(rec) => *rec,
        other => panic!("expected Exhausted(Pages), got {other:?}"),
    };
    assert_eq!(rec0.dimension, BudgetDimension::Pages);
    assert_eq!(rec0.limit, 2);
    assert_eq!(rec0.used, 3);
    assert_eq!(journal.appended(), 1);
    assert!(journal.verify_chain());

    // While inside the window, admit returns Paused { until_ms: 2_000 }.
    assert_eq!(
        charge.admit(1_999),
        Err(LiveQuotaError::Paused { until_ms: 2_000 })
    );

    // Rolling past window end clears usage and lifts the pause.
    assert_eq!(charge.admit(2_000), Ok(()));
    assert_eq!(
        charge.usage(),
        LiveUsage {
            refreshes: 0,
            changes: 0
        }
    );

    // Crossing max_changes in the new window journals BudgetDimension::Rows.
    let err_changes = charge
        .charge(&outcome(8, 5), 2_100, &mut journal)
        .unwrap_err();
    let rec1 = match err_changes {
        LiveQuotaError::Exhausted(rec) => *rec,
        other => panic!("expected Exhausted(Rows), got {other:?}"),
    };
    assert_eq!(rec1.dimension, BudgetDimension::Rows);
    assert_eq!(rec1.limit, 10);
    assert_eq!(rec1.used, 13);
    assert_eq!(rec1.prev, rec0.digest());
    assert_eq!(journal.appended(), 2);
    assert!(journal.verify_chain());
    assert_eq!(
        charge.admit(2_500),
        Err(LiveQuotaError::Paused { until_ms: 3_000 })
    );
}
