#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use ed25519_dalek::SigningKey;
use id_core::freshness::{
    FreshnessToken, Frontier, InputFrontier, InputId, TOKEN_SIGNING_DOMAIN, ViewId,
};

fn key(byte: u8) -> SigningKey {
    SigningKey::from_bytes(&[byte; 32])
}

#[test]
fn issued_token_verifies_and_signing_bytes_carry_domain() {
    let sk = key(11);
    let view = ViewId::of_definition(b"view:feed:v1");
    let frontier = Frontier::from_inputs([
        (InputId::new("posts"), InputFrontier::list(42, 3)),
        (InputId::new("acl"), InputFrontier::relation(7)),
    ]);
    let token = FreshnessToken::issue(view, frontier, 1_763_000_000_000, &sk).unwrap();
    assert!(token.verify_signature());
    let preimage = token.signing_bytes().unwrap();
    assert!(preimage.starts_with(TOKEN_SIGNING_DOMAIN));
    assert_eq!(preimage, token.signing_bytes().unwrap());
}

#[test]
fn mutating_any_signed_field_invalidates_token_signature() {
    let sk = key(12);
    let view = ViewId::of_definition(b"view:feed:v1");
    let frontier = Frontier::from_inputs([(InputId::new("posts"), InputFrontier::list(1, 0))]);
    let base = FreshnessToken::issue(view, frontier, 5000, &sk).unwrap();

    let mut bad_time = base.clone();
    bad_time.issued_at += 1;
    assert!(!bad_time.verify_signature());

    let mut bad_view = base.clone();
    bad_view.view_id = ViewId::of_definition(b"view:feed:v2");
    assert!(!bad_view.verify_signature());

    let mut bad_frontier = base.clone();
    bad_frontier
        .frontier
        .insert(InputId::new("posts"), InputFrontier::list(2, 0));
    assert!(!bad_frontier.verify_signature());

    let mut bad_server = base;
    bad_server.server = key(13).verifying_key();
    assert!(!bad_server.verify_signature());
}
