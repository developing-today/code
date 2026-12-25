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

fn frontier(seq: u64) -> Frontier {
    Frontier::from_inputs([(InputId::new("posts"), InputFrontier::list(seq, 0))])
}

#[test]
fn missing_wrong_view_wrong_server_and_tampered_tokens_yield_no_token() {
    let server = SigningKey::from_bytes(&[31u8; 32]);
    let other = SigningKey::from_bytes(&[32u8; 32]);
    let view = ViewId::of_definition(b"view:a");
    let other_view = ViewId::of_definition(b"view:b");
    let cur = frontier(5);
    let floor = frontier(0);

    assert_eq!(
        check_freshness(None, &view, &server.verifying_key(), &cur, &floor),
        FreshnessVerdict::NoToken
    );

    let wrong_view_tok = FreshnessToken::issue(other_view, cur.clone(), 10, &server).unwrap();
    assert_eq!(
        check_freshness(
            Some(&wrong_view_tok),
            &view,
            &server.verifying_key(),
            &cur,
            &floor
        ),
        FreshnessVerdict::NoToken
    );

    let foreign_tok = FreshnessToken::issue(view, cur.clone(), 10, &other).unwrap();
    assert_eq!(
        check_freshness(
            Some(&foreign_tok),
            &view,
            &server.verifying_key(),
            &cur,
            &floor
        ),
        FreshnessVerdict::NoToken
    );

    let mut tampered = FreshnessToken::issue(view, cur.clone(), 10, &server).unwrap();
    tampered.issued_at = 11;
    assert_eq!(
        check_freshness(
            Some(&tampered),
            &view,
            &server.verifying_key(),
            &cur,
            &floor
        ),
        FreshnessVerdict::NoToken
    );
}
