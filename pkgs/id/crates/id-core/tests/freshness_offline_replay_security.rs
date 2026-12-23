//! Defensive offline-replay and tamper-rejection tests for [`id_core::freshness`].
//!
//! Covers signature/field binding, view/server isolation, non-canonical and
//! malformed CBOR rejection, retention-floor/divergence resync boundaries, and
//! wall-clock skew invariance (`Refs #13094`, `Refs #9128`, `Refs #20785`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::{Signature, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::freshness::{
    DecodeError, FreshnessToken, FreshnessVerdict, Frontier, InputAdvance, InputFrontier, InputId,
    ViewId, check_freshness,
};

const ISSUED_AT: u64 = 1_763_000_000_000;

fn server_key() -> SigningKey {
    SigningKey::from_bytes(&[0x11; 32])
}

fn foreign_server_key() -> SigningKey {
    SigningKey::from_bytes(&[0x22; 32])
}

fn view_a() -> ViewId {
    ViewId::of_definition(b"board:ops + projection:linear + policy:1")
}

fn view_b() -> ViewId {
    ViewId::of_definition(b"board:ops + projection:linear + policy:2")
}

fn make_frontier(posts: (u64, u64), replies: (u64, u64), roles: u64) -> Frontier {
    Frontier::from_inputs([
        (InputId::new("posts"), InputFrontier::list(posts.0, posts.1)),
        (
            InputId::new("replies"),
            InputFrontier::list(replies.0, replies.1),
        ),
        (InputId::new("roles"), InputFrontier::relation(roles)),
    ])
}

fn floor_origin() -> Frontier {
    make_frontier((0, 0), (0, 0), 0)
}

#[test]
fn rejects_tampered_issued_at_as_no_token() {
    let current = make_frontier((10, 2), (20, 1), 4);
    let mut token =
        FreshnessToken::issue(view_a(), current.clone(), ISSUED_AT, &server_key()).unwrap();
    token.issued_at = ISSUED_AT.saturating_add(1);

    assert!(!token.verify_signature());
    assert_eq!(
        check_freshness(
            Some(&token),
            &view_a(),
            &server_key().verifying_key(),
            &current,
            &floor_origin(),
        ),
        FreshnessVerdict::NoToken
    );
}

#[test]
fn rejects_signature_bitflip_and_swapped_server_key_as_no_token() {
    let current = make_frontier((10, 2), (20, 1), 4);
    let token = FreshnessToken::issue(view_a(), current.clone(), ISSUED_AT, &server_key()).unwrap();

    // Single-bit signature mutation must fail verification.
    let mut flipped_sig_bytes = token.signature.to_bytes();
    flipped_sig_bytes[0] ^= 0x01;
    let mut bitflipped = token.clone();
    bitflipped.signature = Signature::from_bytes(&flipped_sig_bytes);
    assert!(!bitflipped.verify_signature());
    assert_eq!(
        check_freshness(
            Some(&bitflipped),
            &view_a(),
            &server_key().verifying_key(),
            &current,
            &floor_origin(),
        ),
        FreshnessVerdict::NoToken
    );

    // Swapping the embedded server verifying key after signing must fail verification.
    let mut swapped_server = token;
    swapped_server.server = foreign_server_key().verifying_key();
    assert!(!swapped_server.verify_signature());
    assert_eq!(
        check_freshness(
            Some(&swapped_server),
            &view_a(),
            &foreign_server_key().verifying_key(),
            &current,
            &floor_origin(),
        ),
        FreshnessVerdict::NoToken
    );
}

#[test]
fn rejects_wrong_view_and_foreign_server_even_at_matching_frontier() {
    let current = make_frontier((10, 2), (20, 1), 4);

    let wrong_view =
        FreshnessToken::issue(view_b(), current.clone(), ISSUED_AT, &server_key()).unwrap();
    assert!(wrong_view.verify_signature());
    assert_eq!(
        check_freshness(
            Some(&wrong_view),
            &view_a(),
            &server_key().verifying_key(),
            &current,
            &floor_origin(),
        ),
        FreshnessVerdict::NoToken
    );

    let foreign =
        FreshnessToken::issue(view_a(), current.clone(), ISSUED_AT, &foreign_server_key()).unwrap();
    assert!(foreign.verify_signature());
    assert_eq!(
        check_freshness(
            Some(&foreign),
            &view_a(),
            &server_key().verifying_key(),
            &current,
            &floor_origin(),
        ),
        FreshnessVerdict::NoToken
    );
}

#[test]
fn resyncs_on_cross_input_divergence_and_tombstone_regression() {
    // Posts advanced while roles regressed -> incomparable -> Resync.
    let held = make_frontier((10, 2), (20, 1), 5);
    let current = make_frontier((12, 2), (20, 1), 4);
    let token = FreshnessToken::issue(view_a(), held, ISSUED_AT, &server_key()).unwrap();
    assert_eq!(
        check_freshness(
            Some(&token),
            &view_a(),
            &server_key().verifying_key(),
            &current,
            &floor_origin(),
        ),
        FreshnessVerdict::Resync
    );

    // Tombstone revision moved past held on retention floor -> Resync even when head_seq is above floor.
    let held_tomb = make_frontier((10, 2), (20, 1), 4);
    let floor_tomb = make_frontier((8, 3), (20, 1), 4);
    let current_tomb = make_frontier((12, 4), (20, 1), 4);
    let tomb_token = FreshnessToken::issue(view_a(), held_tomb, ISSUED_AT, &server_key()).unwrap();
    assert_eq!(
        check_freshness(
            Some(&tomb_token),
            &view_a(),
            &server_key().verifying_key(),
            &current_tomb,
            &floor_tomb,
        ),
        FreshnessVerdict::Resync
    );
}

#[test]
fn resyncs_on_input_kind_change_or_input_set_mismatch() {
    let held = make_frontier((10, 2), (20, 1), 4);
    let token = FreshnessToken::issue(view_a(), held, ISSUED_AT, &server_key()).unwrap();

    // Kind change on `posts` from List to Relation.
    let kind_changed = Frontier::from_inputs([
        (InputId::new("posts"), InputFrontier::relation(10)),
        (InputId::new("replies"), InputFrontier::list(20, 1)),
        (InputId::new("roles"), InputFrontier::relation(4)),
    ]);
    assert_eq!(
        check_freshness(
            Some(&token),
            &view_a(),
            &server_key().verifying_key(),
            &kind_changed,
            &floor_origin(),
        ),
        FreshnessVerdict::Resync
    );

    // Extra input added to current frontier.
    let extra_input = Frontier::from_inputs([
        (InputId::new("posts"), InputFrontier::list(10, 2)),
        (InputId::new("replies"), InputFrontier::list(20, 1)),
        (InputId::new("roles"), InputFrontier::relation(4)),
        (InputId::new("pins"), InputFrontier::relation(1)),
    ]);
    assert_eq!(
        check_freshness(
            Some(&token),
            &view_a(),
            &server_key().verifying_key(),
            &extra_input,
            &floor_origin(),
        ),
        FreshnessVerdict::Resync
    );
}

#[test]
fn issued_at_is_informational_under_extreme_clock_skew() {
    // Per design #9128 §6.4 and §8.4/§8.5, server frontier order is authoritative;
    // extreme wall-clock values (0 or u64::MAX) do not alter the freshness verdict.
    let held = make_frontier((10, 2), (20, 1), 4);
    let current = make_frontier((11, 2), (20, 1), 4);

    for skewed_ts in [0u64, u64::MAX] {
        let token =
            FreshnessToken::issue(view_a(), held.clone(), skewed_ts, &server_key()).unwrap();
        assert_eq!(
            check_freshness(
                Some(&token),
                &view_a(),
                &server_key().verifying_key(),
                &current,
                &floor_origin(),
            ),
            FreshnessVerdict::Delta {
                advanced: vec![InputAdvance {
                    input: InputId::new("posts"),
                    after: InputFrontier::list(10, 2),
                }],
            }
        );
    }
}

#[test]
fn decode_rejects_missing_fields_wrong_lengths_and_truncated_cbor() {
    let token = FreshnessToken::issue(
        view_a(),
        make_frontier((1, 0), (0, 0), 0),
        ISSUED_AT,
        &server_key(),
    )
    .unwrap();
    let encoded = token.encode().unwrap();

    // Truncated byte stream must fail canonical CBOR decoding.
    assert!(FreshnessToken::decode(&encoded[..encoded.len() - 1]).is_err());

    // Wrong-length view_id (31 bytes instead of 32) must be rejected as Malformed.
    let bad_view_id_map = Value::Map(vec![
        (
            Value::Text("view_id".to_owned()),
            Value::Bytes(vec![0u8; 31]),
        ),
        (Value::Text("frontier".to_owned()), Value::Map(Vec::new())),
        (Value::Text("issued_at".to_owned()), Value::UInt(ISSUED_AT)),
        (
            Value::Text("server".to_owned()),
            Value::Bytes(server_key().verifying_key().to_bytes().to_vec()),
        ),
        (
            Value::Text("signature".to_owned()),
            Value::Bytes(token.signature.to_bytes().to_vec()),
        ),
    ]);
    let bad_view_bytes = encode_canonical(&bad_view_id_map).unwrap();
    assert!(matches!(
        FreshnessToken::decode(&bad_view_bytes),
        Err(DecodeError::Malformed(_))
    ));

    // Missing required `signature` field must be rejected as Malformed.
    let missing_sig_map = Value::Map(vec![
        (
            Value::Text("view_id".to_owned()),
            Value::Bytes(view_a().as_bytes().to_vec()),
        ),
        (Value::Text("frontier".to_owned()), Value::Map(Vec::new())),
        (Value::Text("issued_at".to_owned()), Value::UInt(ISSUED_AT)),
        (
            Value::Text("server".to_owned()),
            Value::Bytes(server_key().verifying_key().to_bytes().to_vec()),
        ),
    ]);
    let missing_sig_bytes = encode_canonical(&missing_sig_map).unwrap();
    assert!(matches!(
        FreshnessToken::decode(&missing_sig_bytes),
        Err(DecodeError::Malformed(_))
    ));
}
