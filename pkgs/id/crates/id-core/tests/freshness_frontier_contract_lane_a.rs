//! Host integration tests for `id_core::freshness` frontier ordering,
//! canonical CBOR token round-tripping, and `check_freshness` verdicts.

use std::cmp::Ordering;

use ed25519_dalek::SigningKey;
use id_core::freshness::{
    DecodeError, FreshnessToken, FreshnessVerdict, Frontier, InputAdvance, InputFrontier, InputId,
    ViewId, check_freshness,
};

const ISSUED_AT: u64 = 1_765_000_000_000;

fn server_key() -> SigningKey {
    SigningKey::from_bytes(&[11u8; 32])
}

fn foreign_key() -> SigningKey {
    SigningKey::from_bytes(&[23u8; 32])
}

fn sample_view() -> ViewId {
    ViewId::of_definition(b"view:inbox + projection:v1 + policy:strict")
}

fn sample_frontier(posts: (u64, u64), replies: (u64, u64), acl: u64) -> Frontier {
    Frontier::from_inputs([
        (InputId::new("posts"), InputFrontier::list(posts.0, posts.1)),
        (
            InputId::new("replies"),
            InputFrontier::list(replies.0, replies.1),
        ),
        (InputId::new("acl"), InputFrontier::relation(acl)),
    ])
}

#[test]
fn input_frontier_product_order_distinguishes_comparable_diverged_and_mixed_kinds() {
    let base = InputFrontier::list(10, 2);
    let advanced_seq = InputFrontier::list(12, 2);
    let advanced_both = InputFrontier::list(12, 3);
    let diverged = InputFrontier::list(9, 4);
    let relation = InputFrontier::relation(10);

    assert_eq!(base.compare(&base), Some(Ordering::Equal));
    assert_eq!(base.compare(&advanced_seq), Some(Ordering::Less));
    assert_eq!(advanced_both.compare(&base), Some(Ordering::Greater));
    assert_eq!(base.compare(&diverged), None);
    assert_eq!(base.compare(&relation), None);
    assert_eq!(
        InputFrontier::relation(4).compare(&InputFrontier::relation(9)),
        Some(Ordering::Less)
    );
}

#[test]
fn view_id_of_definition_is_deterministic_and_sensitive_to_changes() {
    let a = ViewId::of_definition(b"board:alpha + filter:open");
    let b = ViewId::of_definition(b"board:alpha + filter:open");
    let c = ViewId::of_definition(b"board:alpha + filter:closed");

    assert_eq!(a, b);
    assert_ne!(a, c);
}

#[test]
fn freshness_token_encode_decode_round_trip_and_tamper_detection() -> Result<(), String> {
    let key = server_key();
    let frontier = sample_frontier((4, 1), (8, 0), 2);
    let token = FreshnessToken::issue(sample_view(), frontier, ISSUED_AT, &key)
        .map_err(|err| format!("issue failed: {err}"))?;

    assert!(token.verify_signature());

    let encoded = token
        .encode()
        .map_err(|err| format!("encode failed: {err}"))?;
    let decoded =
        FreshnessToken::decode(&encoded).map_err(|err| format!("decode failed: {err}"))?;

    assert_eq!(decoded, token);
    assert!(decoded.verify_signature());

    let mut tampered = decoded;
    tampered.issued_at = ISSUED_AT + 1;
    assert!(!tampered.verify_signature());

    let invalid = FreshnessToken::decode(&[0xff, 0x00]);
    assert!(matches!(invalid, Err(DecodeError::NotCanonical(_))));
    Ok(())
}

#[test]
fn check_freshness_returns_nothing_new_delta_resync_and_no_token() -> Result<(), String> {
    let key = server_key();
    let verifying = key.verifying_key();
    let view = sample_view();

    let floor = sample_frontier((2, 0), (5, 0), 1);
    let held = sample_frontier((4, 1), (8, 0), 2);
    let current = sample_frontier((7, 1), (8, 0), 3);

    let token = FreshnessToken::issue(view, held.clone(), ISSUED_AT, &key)
        .map_err(|err| format!("issue failed: {err}"))?;

    // Missing token -> NoToken
    assert_eq!(
        check_freshness(None, &view, &verifying, &current, &floor),
        FreshnessVerdict::NoToken
    );

    // Foreign server key -> NoToken
    assert_eq!(
        check_freshness(
            Some(&token),
            &view,
            &foreign_key().verifying_key(),
            &current,
            &floor,
        ),
        FreshnessVerdict::NoToken
    );

    // Equal frontier -> NothingNew
    assert_eq!(
        check_freshness(Some(&token), &view, &verifying, &held, &floor),
        FreshnessVerdict::NothingNew
    );

    // Monotonic advance within retention floor -> Delta naming only changed inputs in name order
    assert_eq!(
        check_freshness(Some(&token), &view, &verifying, &current, &floor),
        FreshnessVerdict::Delta {
            advanced: vec![
                InputAdvance {
                    input: InputId::new("acl"),
                    after: InputFrontier::relation(2),
                },
                InputAdvance {
                    input: InputId::new("posts"),
                    after: InputFrontier::list(4, 1),
                },
            ],
        }
    );

    // Token below retention floor -> Resync
    let high_floor = sample_frontier((5, 1), (8, 0), 2);
    assert_eq!(
        check_freshness(Some(&token), &view, &verifying, &current, &high_floor),
        FreshnessVerdict::Resync
    );

    // Diverged current frontier (rewritten history) -> Resync
    let diverged = sample_frontier((3, 2), (8, 0), 2);
    assert_eq!(
        check_freshness(Some(&token), &view, &verifying, &diverged, &floor),
        FreshnessVerdict::Resync
    );

    Ok(())
}
