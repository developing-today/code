#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use ed25519_dalek::SigningKey;
use id_core::freshness::{FreshnessToken, Frontier, InputFrontier, InputId, ViewId};

#[test]
fn roundtrip_empty_and_multi_input_tokens() {
    let sk = SigningKey::from_bytes(&[21u8; 32]);
    let view = ViewId::of_definition(b"view:roundtrip");

    let empty_tok = FreshnessToken::issue(view, Frontier::new(), 0, &sk).unwrap();
    let empty_bytes = empty_tok.encode().unwrap();
    let decoded_empty = FreshnessToken::decode(&empty_bytes).unwrap();
    assert_eq!(decoded_empty, empty_tok);
    assert!(decoded_empty.verify_signature());

    let frontier = Frontier::from_inputs([
        (InputId::new("comments"), InputFrontier::list(99, 4)),
        (InputId::new("members"), InputFrontier::relation(12)),
        (InputId::new("topics"), InputFrontier::list(15, 0)),
    ]);
    let tok = FreshnessToken::issue(view, frontier, 1_763_555_000_000, &sk).unwrap();
    let bytes1 = tok.encode().unwrap();
    let bytes2 = tok.encode().unwrap();
    assert_eq!(bytes1, bytes2);
    let decoded = FreshnessToken::decode(&bytes1).unwrap();
    assert_eq!(decoded, tok);
    assert!(decoded.verify_signature());
}
