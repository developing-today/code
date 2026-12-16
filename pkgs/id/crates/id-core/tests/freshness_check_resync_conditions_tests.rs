#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use ed25519_dalek::SigningKey;
use id_core::freshness::{
    FreshnessToken, FreshnessVerdict, Frontier, InputFrontier, InputId, ViewId, check_freshness,
};

fn make_frontier(posts: (u64, u64), members: u64) -> Frontier {
    Frontier::from_inputs([
        (InputId::new("posts"), InputFrontier::list(posts.0, posts.1)),
        (InputId::new("members"), InputFrontier::relation(members)),
    ])
}

#[test]
fn resync_on_retention_floor_rewrite_divergence_and_schema_change() {
    let sk = SigningKey::from_bytes(&[61u8; 32]);
    let view = ViewId::of_definition(b"view:resync");
    let floor = make_frontier((10, 1), 5);
    let current = make_frontier((20, 2), 8);

    // Below retention floor.
    let aged = FreshnessToken::issue(view, make_frontier((9, 1), 5), 100, &sk).unwrap();
    assert_eq!(
        check_freshness(Some(&aged), &view, &sk.verifying_key(), &current, &floor),
        FreshnessVerdict::Resync
    );

    // Ahead of current (history rewrite).
    let ahead = FreshnessToken::issue(view, make_frontier((25, 2), 8), 100, &sk).unwrap();
    assert_eq!(
        check_freshness(Some(&ahead), &view, &sk.verifying_key(), &current, &floor),
        FreshnessVerdict::Resync
    );

    // Diverged diagonally.
    let diverged = FreshnessToken::issue(view, make_frontier((15, 3), 6), 100, &sk).unwrap();
    assert_eq!(
        check_freshness(
            Some(&diverged),
            &view,
            &sk.verifying_key(),
            &current,
            &floor
        ),
        FreshnessVerdict::Resync
    );

    // Different input key set.
    let other_keys = Frontier::from_inputs([(InputId::new("posts"), InputFrontier::list(15, 1))]);
    let schema = FreshnessToken::issue(view, other_keys, 100, &sk).unwrap();
    assert_eq!(
        check_freshness(Some(&schema), &view, &sk.verifying_key(), &current, &floor),
        FreshnessVerdict::Resync
    );
}
