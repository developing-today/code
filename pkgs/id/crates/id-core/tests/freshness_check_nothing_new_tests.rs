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

#[test]
fn matching_frontier_returns_nothing_new_regardless_of_timestamp() {
    let sk = SigningKey::from_bytes(&[41u8; 32]);
    let view = ViewId::of_definition(b"view:latest");
    let cur = Frontier::from_inputs([
        (InputId::new("posts"), InputFrontier::list(20, 2)),
        (InputId::new("roles"), InputFrontier::relation(9)),
    ]);
    let tok_old = FreshnessToken::issue(view, cur.clone(), 1, &sk).unwrap();
    let tok_new = FreshnessToken::issue(view, cur.clone(), 9_999_999, &sk).unwrap();

    assert_eq!(
        check_freshness(Some(&tok_old), &view, &sk.verifying_key(), &cur, &cur),
        FreshnessVerdict::NothingNew
    );
    assert_eq!(
        check_freshness(Some(&tok_new), &view, &sk.verifying_key(), &cur, &cur),
        FreshnessVerdict::NothingNew
    );
}
