#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_groups::groups::warnings::{Evaluator, Observation, Warning, log};
use p2panda_core::Hash;

#[test]
fn server_provisioned_groups_never_warn() {
    let mut eval = Evaluator::default();
    let group = Hash::from_bytes([4u8; 32]);
    let warnings = eval.observe(
        &Observation {
            group,
            client_made: false,
            members: 2_000,
            readds: &[100, 101, 102, 103, 104],
        },
        105,
    );
    assert!(warnings.is_empty());
}

#[test]
fn warnings_are_isolated_per_group_and_messages_include_counts() {
    let mut eval = Evaluator::default();
    let g1 = Hash::from_bytes([10u8; 32]);
    let g2 = Hash::from_bytes([20u8; 32]);

    let w1 = eval.observe(
        &Observation {
            group: g1,
            client_made: true,
            members: 96,
            readds: &[10, 20, 30, 40],
        },
        50,
    );
    assert_eq!(w1.len(), 2);
    assert!(w1[0].message().contains("96"));
    assert!(w1[1].message().contains("4 device re-adds"));
    log(&g1, &w1);

    let w2 = eval.observe(
        &Observation {
            group: g2,
            client_made: true,
            members: 96,
            readds: &[],
        },
        50,
    );
    assert_eq!(
        w2,
        vec![Warning::Size {
            threshold: 96,
            members: 96,
        }]
    );
}
