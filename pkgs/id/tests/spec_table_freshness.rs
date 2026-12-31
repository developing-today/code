//! Spec-derived test table: `freshness` frontiers, tokens, and verdicts (issue #20793).
//!
//! Contract in `pkgs/id/crates/id-core/src/freshness.rs`:
//! - `InputFrontier::compare` defines the product partial order on `List(head_seq,
//!   tombstone_revision)`, total order on `Relation(checkpoint)`, and `None` across
//!   mismatched kinds or divergent list components.
//! - `Frontier::compare` is component-wise across identical input sets and returns
//!   `None` for differing input sets, kind changes, or opposite-direction movement.
//! - `FreshnessToken::issue` / `encode` / `decode` use canonical CBOR and Ed25519
//!   over `TOKEN_SIGNING_DOMAIN || encode_canonical(signed_fields)`. Every field is
//!   critical: unknown, missing, or wrong-kind fields fail with `DecodeError::Malformed`,
//!   and non-canonical CBOR bytes fail with `DecodeError::NotCanonical`.
//! - `check_freshness` returns:
//!   - `NoToken` when `token` is `None` or fails view, server, or signature checks;
//!   - `NothingNew` when `held == current` (independent of `issued_at`);
//!   - `Delta { advanced }` when `oldest_reachable <= held < current`, listing only
//!     changed inputs in sorted `InputId` order with the token's prior mark;
//!   - `Resync` when `held` falls below `oldest_reachable`, exceeds `current`,
//!     diverges, or covers a different input set.
//!
//! Coverage statement: covers product/frontier partial-order tables, token CBOR
//! round-trip and strict rejection cases, and all four `FreshnessVerdict` branches.
//!
//! ABI boundary: pure Rust spec-derived integration test table; defines no `extern`
//! FFI exports, host shims, or Roc platform bindings. Audited against
//! `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`,
//! and `pkgs/id/examples/roc-stdio/platform.roc` (zero FFI/binding drift).

use std::cmp::Ordering;

use ed25519_dalek::{Signature, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::freshness::{
    DecodeError, FreshnessToken, FreshnessVerdict, Frontier, InputAdvance, InputFrontier, InputId,
    TOKEN_SIGNING_DOMAIN, ViewId, check_freshness,
};

fn server_key() -> SigningKey {
    SigningKey::from_bytes(&[0x07; 32])
}

fn other_key() -> SigningKey {
    SigningKey::from_bytes(&[0x09; 32])
}

fn view_v1() -> ViewId {
    ViewId::of_definition(b"board:main|proj:tree|policy:1")
}

fn view_v2() -> ViewId {
    ViewId::of_definition(b"board:main|proj:tree|policy:2")
}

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
fn spec_table_input_and_frontier_partial_order() {
    let input_cases: [(&str, InputFrontier, InputFrontier, Option<Ordering>); 7] = [
        (
            "list_equal",
            InputFrontier::list(5, 2),
            InputFrontier::list(5, 2),
            Some(Ordering::Equal),
        ),
        (
            "list_head_less",
            InputFrontier::list(4, 2),
            InputFrontier::list(5, 2),
            Some(Ordering::Less),
        ),
        (
            "list_tombstone_greater",
            InputFrontier::list(5, 3),
            InputFrontier::list(5, 2),
            Some(Ordering::Greater),
        ),
        (
            "list_diverged",
            InputFrontier::list(6, 1),
            InputFrontier::list(5, 2),
            None,
        ),
        (
            "relation_less",
            InputFrontier::relation(1),
            InputFrontier::relation(2),
            Some(Ordering::Less),
        ),
        (
            "relation_equal",
            InputFrontier::relation(2),
            InputFrontier::relation(2),
            Some(Ordering::Equal),
        ),
        (
            "kind_mismatch",
            InputFrontier::list(1, 0),
            InputFrontier::relation(1),
            None,
        ),
    ];

    for (name, a, b, expected) in input_cases {
        assert_eq!(a.compare(&b), expected, "input case {name}");
    }

    let f_base = make_frontier((10, 1), (20, 2), 5);
    let f_ahead = make_frontier((12, 1), (20, 3), 5);
    let f_diverged = make_frontier((12, 1), (19, 2), 5);
    let f_subset = Frontier::from_inputs([(InputId::new("members"), InputFrontier::relation(5))]);

    assert_eq!(f_base.compare(&f_base), Some(Ordering::Equal));
    assert_eq!(f_base.compare(&f_ahead), Some(Ordering::Less));
    assert_eq!(f_ahead.compare(&f_base), Some(Ordering::Greater));
    assert_eq!(f_base.compare(&f_diverged), None);
    assert_eq!(f_base.compare(&f_subset), None);
    assert_eq!(f_base.partial_cmp(&f_ahead), Some(Ordering::Less));
}

#[test]
fn spec_table_token_encode_decode_and_strict_rejections() -> Result<(), Box<dyn std::error::Error>>
{
    assert_eq!(TOKEN_SIGNING_DOMAIN, b"id/freshness-token/v1\0");

    let sk = server_key();
    let frontier = make_frontier((10, 1), (20, 2), 5);
    let token = FreshnessToken::issue(view_v1(), frontier, 1_763_000_000_000, &sk)?;
    assert!(token.verify_signature());
    assert!(token.signing_bytes()?.starts_with(TOKEN_SIGNING_DOMAIN));

    let encoded = token.encode()?;
    let decoded = FreshnessToken::decode(&encoded)?;
    assert_eq!(decoded, token);
    assert!(decoded.verify_signature());

    // Non-canonical CBOR (truncated byte stream) -> NotCanonical.
    assert!(matches!(
        FreshnessToken::decode(&[0xff]),
        Err(DecodeError::NotCanonical(_))
    ));

    // Canonical non-map value -> Malformed.
    let not_a_map = encode_canonical(&Value::UInt(42))?;
    assert_eq!(
        FreshnessToken::decode(&not_a_map),
        Err(DecodeError::Malformed("token is not a map"))
    );

    // Unknown top-level field -> Malformed.
    let unknown_field = encode_canonical(&Value::Map(vec![(
        Value::Text("extra".to_owned()),
        Value::UInt(1),
    )]))?;
    assert_eq!(
        FreshnessToken::decode(&unknown_field),
        Err(DecodeError::Malformed("unknown token field"))
    );

    // Missing required field (`signature`) -> Malformed.
    let missing_sig = encode_canonical(&Value::Map(vec![
        (
            Value::Text("view_id".to_owned()),
            Value::Bytes(view_v1().as_bytes().to_vec()),
        ),
        (Value::Text("frontier".to_owned()), Value::Map(Vec::new())),
        (Value::Text("issued_at".to_owned()), Value::UInt(1)),
        (
            Value::Text("server".to_owned()),
            Value::Bytes(sk.verifying_key().to_bytes().to_vec()),
        ),
    ]))?;
    assert_eq!(
        FreshnessToken::decode(&missing_sig),
        Err(DecodeError::Malformed("missing signature"))
    );

    // Cross-kind input frontier (`list` carrying `checkpoint`) -> Malformed.
    let bad_input_frontier = encode_canonical(&Value::Map(vec![
        (
            Value::Text("view_id".to_owned()),
            Value::Bytes(view_v1().as_bytes().to_vec()),
        ),
        (
            Value::Text("frontier".to_owned()),
            Value::Map(vec![(
                Value::Text("topics".to_owned()),
                Value::Map(vec![
                    (
                        Value::Text("kind".to_owned()),
                        Value::Text("list".to_owned()),
                    ),
                    (Value::Text("head_seq".to_owned()), Value::UInt(1)),
                    (Value::Text("tombstone_revision".to_owned()), Value::UInt(0)),
                    (Value::Text("checkpoint".to_owned()), Value::UInt(9)),
                ]),
            )]),
        ),
        (Value::Text("issued_at".to_owned()), Value::UInt(1)),
        (
            Value::Text("server".to_owned()),
            Value::Bytes(sk.verifying_key().to_bytes().to_vec()),
        ),
        (
            Value::Text("signature".to_owned()),
            Value::Bytes(vec![0u8; 64]),
        ),
    ]))?;
    assert_eq!(
        FreshnessToken::decode(&bad_input_frontier),
        Err(DecodeError::Malformed("list input carries a checkpoint"))
    );

    Ok(())
}

#[test]
fn spec_table_check_freshness_verdicts() -> Result<(), Box<dyn std::error::Error>> {
    let sk = server_key();
    let vk = sk.verifying_key();
    let other_sk = other_key();
    let view = view_v1();

    let floor = make_frontier((5, 0), (10, 0), 2);
    let current = make_frontier((12, 1), (20, 2), 5);

    let tok_current = FreshnessToken::issue(view, current.clone(), 0, &sk)?;
    let tok_behind = FreshnessToken::issue(view, make_frontier((10, 1), (20, 2), 3), 1_000, &sk)?;
    let tok_at_floor = FreshnessToken::issue(view, floor.clone(), 1_000, &sk)?;
    let tok_aged_out = FreshnessToken::issue(view, make_frontier((4, 0), (10, 0), 2), 1_000, &sk)?;
    let tok_ahead = FreshnessToken::issue(view, make_frontier((13, 1), (20, 2), 5), 1_000, &sk)?;
    let tok_diverged = FreshnessToken::issue(view, make_frontier((12, 0), (21, 2), 5), 1_000, &sk)?;
    let tok_diff_inputs = FreshnessToken::issue(
        view,
        Frontier::from_inputs([(InputId::new("members"), InputFrontier::relation(5))]),
        1_000,
        &sk,
    )?;
    let tok_wrong_view = FreshnessToken::issue(view_v2(), current.clone(), 1_000, &sk)?;
    let tok_wrong_server = FreshnessToken::issue(view, current.clone(), 1_000, &other_sk)?;
    let mut tok_bad_sig = tok_current.clone();
    tok_bad_sig.signature = Signature::from_bytes(&[0u8; 64]);

    let cases: [(&str, Option<&FreshnessToken>, FreshnessVerdict); 11] = [
        ("none_presented", None, FreshnessVerdict::NoToken),
        (
            "wrong_view_id",
            Some(&tok_wrong_view),
            FreshnessVerdict::NoToken,
        ),
        (
            "wrong_server",
            Some(&tok_wrong_server),
            FreshnessVerdict::NoToken,
        ),
        (
            "tampered_signature",
            Some(&tok_bad_sig),
            FreshnessVerdict::NoToken,
        ),
        (
            "unchanged_even_with_zero_issued_at",
            Some(&tok_current),
            FreshnessVerdict::NothingNew,
        ),
        (
            "delta_two_changed_inputs_in_sorted_order",
            Some(&tok_behind),
            FreshnessVerdict::Delta {
                advanced: vec![
                    InputAdvance {
                        input: InputId::new("members"),
                        after: InputFrontier::relation(3),
                    },
                    InputAdvance {
                        input: InputId::new("topics"),
                        after: InputFrontier::list(10, 1),
                    },
                ],
            },
        ),
        (
            "delta_at_exact_retention_floor",
            Some(&tok_at_floor),
            FreshnessVerdict::Delta {
                advanced: vec![
                    InputAdvance {
                        input: InputId::new("comments"),
                        after: InputFrontier::list(10, 0),
                    },
                    InputAdvance {
                        input: InputId::new("members"),
                        after: InputFrontier::relation(2),
                    },
                    InputAdvance {
                        input: InputId::new("topics"),
                        after: InputFrontier::list(5, 0),
                    },
                ],
            },
        ),
        (
            "aged_out_below_floor",
            Some(&tok_aged_out),
            FreshnessVerdict::Resync,
        ),
        (
            "ahead_of_current_rewrite",
            Some(&tok_ahead),
            FreshnessVerdict::Resync,
        ),
        (
            "diverged_from_current",
            Some(&tok_diverged),
            FreshnessVerdict::Resync,
        ),
        (
            "different_input_set",
            Some(&tok_diff_inputs),
            FreshnessVerdict::Resync,
        ),
    ];

    for (name, presented, expected) in cases {
        assert_eq!(
            check_freshness(presented, &view, &vk, &current, &floor),
            expected,
            "verdict case {name}"
        );
    }
    Ok(())
}
