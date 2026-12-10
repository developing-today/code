#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::freshness::{Frontier, InputFrontier, InputId};

#[test]
fn frontier_insert_replace_get_and_len() {
    let mut f = Frontier::new();
    assert!(f.is_empty());
    assert_eq!(f.len(), 0);

    let prev = f.insert(InputId::new("topics"), InputFrontier::list(3, 0));
    assert!(prev.is_none());
    assert!(!f.is_empty());
    assert_eq!(f.len(), 1);
    assert_eq!(
        f.get(&InputId::new("topics")),
        Some(InputFrontier::list(3, 0))
    );

    let replaced = f.insert(InputId::new("topics"), InputFrontier::list(4, 1));
    assert_eq!(replaced, Some(InputFrontier::list(3, 0)));
    assert_eq!(f.len(), 1);
    assert_eq!(
        f.get(&InputId::new("topics")),
        Some(InputFrontier::list(4, 1))
    );
    assert_eq!(f.get(&InputId::new("missing")), None);
}

#[test]
fn frontier_from_inputs_iterates_in_sorted_input_name_order() {
    let f = Frontier::from_inputs([
        (InputId::new("zeta"), InputFrontier::relation(9)),
        (InputId::new("alpha"), InputFrontier::list(1, 0)),
        (InputId::new("middle"), InputFrontier::relation(4)),
    ]);
    let names: Vec<&str> = f.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(names, vec!["alpha", "middle", "zeta"]);
}
