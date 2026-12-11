#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use ed25519_dalek::SigningKey;
use id_core::freshness::{
    FreshnessToken, FreshnessVerdict, Frontier, InputAdvance, InputFrontier, InputId, ViewId,
    check_freshness,
};

fn make_frontier(topics: (u64, u64), comments: (u64, u64), members: u64) -> Frontier {
    Frontier::from_inputs([
        (
            InputId::new("topics"),
            InputFrontier::list(topics.0, topics.1),
        ),
        (
            InputId::new("comments"),
            InputFrontier::list(comments.0, comments.1),
        ),
        (InputId::new("members"), InputFrontier::relation(members)),
    ])
}

#[test]
fn delta_lists_only_advanced_inputs_in_sorted_order() {
    let sk = SigningKey::from_bytes(&[51u8; 32]);
    let view = ViewId::of_definition(b"view:delta");
    let floor = make_frontier((5, 0), (10, 1), 2);
    let held = make_frontier((5, 0), (10, 1), 2); // exact floor boundary
    let current = make_frontier((8, 0), (10, 1), 5);

    let tok = FreshnessToken::issue(view, held, 1000, &sk).unwrap();
    let verdict = check_freshness(Some(&tok), &view, &sk.verifying_key(), &current, &floor);
    assert_eq!(
        verdict,
        FreshnessVerdict::Delta {
            advanced: vec![
                InputAdvance {
                    input: InputId::new("members"),
                    after: InputFrontier::relation(2),
                },
                InputAdvance {
                    input: InputId::new("topics"),
                    after: InputFrontier::list(5, 0),
                },
            ],
        }
    );
}
