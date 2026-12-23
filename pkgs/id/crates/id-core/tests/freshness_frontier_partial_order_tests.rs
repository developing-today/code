#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::freshness::{Frontier, InputFrontier, InputId};
use std::cmp::Ordering;

fn sample_frontier(topics: (u64, u64), members: u64) -> Frontier {
    Frontier::from_inputs([
        (
            InputId::new("topics"),
            InputFrontier::list(topics.0, topics.1),
        ),
        (InputId::new("members"), InputFrontier::relation(members)),
    ])
}

#[test]
fn frontier_partial_order_handles_empty_equal_and_advance() {
    assert_eq!(
        Frontier::new().compare(&Frontier::new()),
        Some(Ordering::Equal)
    );
    let a = sample_frontier((10, 1), 4);
    let b = sample_frontier((10, 1), 4);
    let c = sample_frontier((12, 1), 5);
    assert_eq!(a.partial_cmp(&b), Some(Ordering::Equal));
    assert_eq!(a.partial_cmp(&c), Some(Ordering::Less));
    assert_eq!(c.partial_cmp(&a), Some(Ordering::Greater));
}

#[test]
fn frontier_partial_order_returns_none_for_divergent_or_mismatched_keys() {
    let a = sample_frontier((10, 1), 5);
    let b = sample_frontier((11, 1), 4);
    assert_eq!(a.compare(&b), None);

    let extra = Frontier::from_inputs([
        (InputId::new("topics"), InputFrontier::list(10, 1)),
        (InputId::new("members"), InputFrontier::relation(5)),
        (InputId::new("pins"), InputFrontier::relation(1)),
    ]);
    assert_eq!(a.compare(&extra), None);
    assert_eq!(extra.compare(&a), None);
}
