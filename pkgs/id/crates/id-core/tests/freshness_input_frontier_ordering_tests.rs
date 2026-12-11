#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::freshness::InputFrontier;
use std::cmp::Ordering;

#[test]
fn list_input_frontier_componentwise_comparison() {
    let base = InputFrontier::list(10, 2);
    assert_eq!(
        base.compare(&InputFrontier::list(10, 2)),
        Some(Ordering::Equal)
    );
    assert_eq!(
        base.compare(&InputFrontier::list(11, 2)),
        Some(Ordering::Less)
    );
    assert_eq!(
        base.compare(&InputFrontier::list(10, 3)),
        Some(Ordering::Less)
    );
    assert_eq!(
        base.compare(&InputFrontier::list(12, 4)),
        Some(Ordering::Less)
    );
    assert_eq!(
        base.compare(&InputFrontier::list(9, 2)),
        Some(Ordering::Greater)
    );
    assert_eq!(
        base.compare(&InputFrontier::list(10, 1)),
        Some(Ordering::Greater)
    );
    // Diagonal movement is incomparable.
    assert_eq!(base.compare(&InputFrontier::list(11, 1)), None);
    assert_eq!(base.compare(&InputFrontier::list(9, 3)), None);
}

#[test]
fn relation_and_cross_kind_input_frontier_comparison() {
    let r1 = InputFrontier::relation(5);
    let r2 = InputFrontier::relation(8);
    assert_eq!(r1.compare(&r1), Some(Ordering::Equal));
    assert_eq!(r1.compare(&r2), Some(Ordering::Less));
    assert_eq!(r2.compare(&r1), Some(Ordering::Greater));
    // List vs Relation is always incomparable.
    let list = InputFrontier::list(5, 0);
    assert_eq!(list.compare(&r1), None);
    assert_eq!(r1.compare(&list), None);
}
