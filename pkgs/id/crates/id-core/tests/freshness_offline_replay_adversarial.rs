//! Defensive offline-replay verification tests for `id_core::freshness`
//! (Refs #13094, Refs #9128).
//!
//! Exercises wall-clock independence, domain-separated Ed25519 signature
//! binding, strict canonical CBOR critical-field rejection, cross-kind field
//! smuggling, retention-floor boundaries, multi-input divergence, and
//! `u64::MAX` high-water mark saturation.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::cmp::Ordering;

use ed25519_dalek::{Signature, Signer as _, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::freshness::{
    DecodeError, FreshnessToken, FreshnessVerdict, Frontier, InputAdvance, InputFrontier, InputId,
    TOKEN_SIGNING_DOMAIN, ViewId, check_freshness,
};

fn server_key() -> SigningKey {
    SigningKey::from_bytes(&[0x31u8; 32])
}

fn foreign_key() -> SigningKey {
    SigningKey::from_bytes(&[0x52u8; 32])
}

fn view_v1() -> ViewId {
    ViewId::of_definition(b"board:ops + projection:linear-feed + policy:rev-1")
}

fn std_frontier(topics: (u64, u64), comments: (u64, u64), members: u64) -> Frontier {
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

fn origin_floor() -> Frontier {
    std_frontier((0, 0), (0, 0), 0)
}

#[test]
fn extreme_issued_at_wall_clock_skew_never_expires_valid_token() {
    let key = server_key();
    let held = std_frontier((10, 2), (4, 1), 7);
    let current = std_frontier((12, 2), (4, 1), 7);

    for issued_at in [0u64, 1, 1_763_000_000_000, u64::MAX - 1, u64::MAX] {
        let token = FreshnessToken::issue(view_v1(), held.clone(), issued_at, &key).unwrap();
        assert!(token.verify_signature());
        assert_eq!(
            check_freshness(
                Some(&token),
                &view_v1(),
                &key.verifying_key(),
                &current,
                &origin_floor(),
            ),
            FreshnessVerdict::Delta {
                advanced: vec![InputAdvance {
                    input: InputId::new("topics"),
                    after: InputFrontier::list(10, 2),
                }],
            }
        );
    }
}

#[test]
fn tampering_issued_at_post_signing_degrades_to_no_token() {
    let key = server_key();
    let frontier = std_frontier((5, 1), (9, 0), 3);
    let mut token =
        FreshnessToken::issue(view_v1(), frontier.clone(), 1_700_000_000_000, &key).unwrap();
    token.issued_at = token.issued_at.saturating_add(1);

    assert!(!token.verify_signature());
    assert_eq!(
        check_freshness(
            Some(&token),
            &view_v1(),
            &key.verifying_key(),
            &frontier,
            &origin_floor(),
        ),
        FreshnessVerdict::NoToken
    );
}

#[test]
fn signature_without_domain_prefix_or_with_flipped_bit_is_rejected() {
    let key = server_key();
    let frontier = std_frontier((5, 1), (9, 0), 3);
    let token = FreshnessToken::issue(view_v1(), frontier.clone(), 42, &key).unwrap();
    let signing_bytes = token.signing_bytes().unwrap();
    assert!(signing_bytes.starts_with(TOKEN_SIGNING_DOMAIN));
    assert_eq!(TOKEN_SIGNING_DOMAIN.last(), Some(&0u8));

    // Sign only the CBOR payload without TOKEN_SIGNING_DOMAIN.
    let undomained_sig = key.sign(&signing_bytes[TOKEN_SIGNING_DOMAIN.len()..]);
    let mut undomained = token.clone();
    undomained.signature = undomained_sig;
    assert!(!undomained.verify_signature());
    assert_eq!(
        check_freshness(
            Some(&undomained),
            &view_v1(),
            &key.verifying_key(),
            &frontier,
            &origin_floor(),
        ),
        FreshnessVerdict::NoToken
    );

    // Flip one bit in the Ed25519 signature.
    let mut sig_bytes = token.signature.to_bytes();
    sig_bytes[0] ^= 0x01;
    let mut bit_flipped = token.clone();
    bit_flipped.signature = Signature::from_bytes(&sig_bytes);
    assert!(!bit_flipped.verify_signature());
    assert_eq!(
        check_freshness(
            Some(&bit_flipped),
            &view_v1(),
            &key.verifying_key(),
            &frontier,
            &origin_floor(),
        ),
        FreshnessVerdict::NoToken
    );

    // Substitute another server's verifying key while keeping original signature.
    let mut key_swapped = token;
    key_swapped.server = foreign_key().verifying_key();
    assert!(!key_swapped.verify_signature());
    assert_eq!(
        check_freshness(
            Some(&key_swapped),
            &view_v1(),
            &foreign_key().verifying_key(),
            &frontier,
            &origin_floor(),
        ),
        FreshnessVerdict::NoToken
    );
}

#[test]
fn decode_rejects_trailing_bytes_and_truncations() {
    let key = server_key();
    let token =
        FreshnessToken::issue(view_v1(), std_frontier((2, 0), (3, 1), 1), 1_000, &key).unwrap();
    let encoded = token.encode().unwrap();

    let mut with_trailing = encoded.clone();
    with_trailing.push(0x00);
    assert!(matches!(
        FreshnessToken::decode(&with_trailing),
        Err(DecodeError::NotCanonical(_))
    ));

    for cut in [1usize, encoded.len() / 2, encoded.len() - 1] {
        assert!(matches!(
            FreshnessToken::decode(&encoded[..cut]),
            Err(DecodeError::NotCanonical(_))
        ));
    }
}

#[test]
fn decode_rejects_missing_required_fields_and_bad_lengths() {
    let key = server_key();
    let token =
        FreshnessToken::issue(view_v1(), std_frontier((1, 0), (1, 0), 1), 10, &key).unwrap();
    let base_entries = || -> Vec<(Value, Value)> {
        vec![
            (
                Value::Text("view_id".to_owned()),
                Value::Bytes(token.view_id.as_bytes().to_vec()),
            ),
            (Value::Text("frontier".to_owned()), Value::Map(Vec::new())),
            (Value::Text("issued_at".to_owned()), Value::UInt(10)),
            (
                Value::Text("server".to_owned()),
                Value::Bytes(token.server.to_bytes().to_vec()),
            ),
            (
                Value::Text("signature".to_owned()),
                Value::Bytes(token.signature.to_bytes().to_vec()),
            ),
        ]
    };

    for missing in ["view_id", "frontier", "issued_at", "server", "signature"] {
        let entries: Vec<(Value, Value)> = base_entries()
            .into_iter()
            .filter(|(k, _)| *k != Value::Text(missing.to_owned()))
            .collect();
        let bytes = encode_canonical(&Value::Map(entries)).unwrap();
        assert!(
            matches!(
                FreshnessToken::decode(&bytes),
                Err(DecodeError::Malformed(_))
            ),
            "missing field {missing} must be rejected"
        );
    }

    // Wrong-length view_id (31 bytes), server (31 bytes), signature (63 bytes).
    for (field_name, bad_len) in [("view_id", 31usize), ("server", 31), ("signature", 63)] {
        let entries: Vec<(Value, Value)> = base_entries()
            .into_iter()
            .map(|(k, v)| {
                if k == Value::Text(field_name.to_owned()) {
                    (k, Value::Bytes(vec![0xAAu8; bad_len]))
                } else {
                    (k, v)
                }
            })
            .collect();
        let bytes = encode_canonical(&Value::Map(entries)).unwrap();
        assert!(
            matches!(
                FreshnessToken::decode(&bytes),
                Err(DecodeError::Malformed(_))
            ),
            "bad length on {field_name} must be rejected"
        );
    }
}

#[test]
fn decode_rejects_cross_kind_input_frontier_field_smuggling() {
    let key = server_key();
    let token = FreshnessToken::issue(view_v1(), Frontier::new(), 10, &key).unwrap();

    let bad_components = [
        // List smuggling a relation checkpoint.
        Value::Map(vec![
            (
                Value::Text("kind".to_owned()),
                Value::Text("list".to_owned()),
            ),
            (Value::Text("head_seq".to_owned()), Value::UInt(1)),
            (Value::Text("tombstone_revision".to_owned()), Value::UInt(0)),
            (Value::Text("checkpoint".to_owned()), Value::UInt(5)),
        ]),
        // List missing tombstone_revision.
        Value::Map(vec![
            (
                Value::Text("kind".to_owned()),
                Value::Text("list".to_owned()),
            ),
            (Value::Text("head_seq".to_owned()), Value::UInt(1)),
        ]),
        // Relation smuggling list fields.
        Value::Map(vec![
            (
                Value::Text("kind".to_owned()),
                Value::Text("relation".to_owned()),
            ),
            (Value::Text("checkpoint".to_owned()), Value::UInt(5)),
            (Value::Text("head_seq".to_owned()), Value::UInt(1)),
        ]),
        // Unknown kind.
        Value::Map(vec![
            (
                Value::Text("kind".to_owned()),
                Value::Text("snapshot".to_owned()),
            ),
            (Value::Text("checkpoint".to_owned()), Value::UInt(5)),
        ]),
    ];

    for (idx, bad_component) in bad_components.into_iter().enumerate() {
        let frontier_map = Value::Map(vec![(Value::Text("topics".to_owned()), bad_component)]);
        let entries = vec![
            (
                Value::Text("view_id".to_owned()),
                Value::Bytes(token.view_id.as_bytes().to_vec()),
            ),
            (Value::Text("frontier".to_owned()), frontier_map),
            (Value::Text("issued_at".to_owned()), Value::UInt(10)),
            (
                Value::Text("server".to_owned()),
                Value::Bytes(token.server.to_bytes().to_vec()),
            ),
            (
                Value::Text("signature".to_owned()),
                Value::Bytes(token.signature.to_bytes().to_vec()),
            ),
        ];
        let bytes = encode_canonical(&Value::Map(entries)).unwrap();
        assert!(
            matches!(
                FreshnessToken::decode(&bytes),
                Err(DecodeError::Malformed(_))
            ),
            "malformed component case #{idx} must fail decode"
        );
    }
}

#[test]
fn retention_floor_tombstone_regression_and_diverged_inputs_force_resync() {
    let key = server_key();

    // Tombstone revision aged past floor even though head_seq is above floor.
    let held = std_frontier((10, 1), (9, 0), 3);
    let floor = std_frontier((5, 2), (9, 0), 3);
    let current = std_frontier((12, 3), (9, 0), 3);
    let token = FreshnessToken::issue(view_v1(), held, 100, &key).unwrap();
    assert_eq!(
        check_freshness(
            Some(&token),
            &view_v1(),
            &key.verifying_key(),
            &current,
            &floor,
        ),
        FreshnessVerdict::Resync
    );

    // Cross-input regression: topics advanced while comments regressed.
    let held_cross = std_frontier((5, 1), (10, 0), 3);
    let current_cross = std_frontier((8, 1), (9, 0), 3);
    assert_eq!(held_cross.compare(&current_cross), None);
    let token_cross = FreshnessToken::issue(view_v1(), held_cross, 100, &key).unwrap();
    assert_eq!(
        check_freshness(
            Some(&token_cross),
            &view_v1(),
            &key.verifying_key(),
            &current_cross,
            &origin_floor(),
        ),
        FreshnessVerdict::Resync
    );

    // Input kind flip under the same InputId forces Resync.
    let held_kind = Frontier::from_inputs([(InputId::new("topics"), InputFrontier::list(5, 1))]);
    let current_kind =
        Frontier::from_inputs([(InputId::new("topics"), InputFrontier::relation(5))]);
    assert_eq!(held_kind.compare(&current_kind), None);
    let token_kind = FreshnessToken::issue(view_v1(), held_kind, 100, &key).unwrap();
    assert_eq!(
        check_freshness(
            Some(&token_kind),
            &view_v1(),
            &key.verifying_key(),
            &current_kind,
            &Frontier::from_inputs([(InputId::new("topics"), InputFrontier::relation(0))]),
        ),
        FreshnessVerdict::Resync
    );
}

#[test]
fn empty_frontier_and_u64_max_boundary_behave_deterministically() {
    let key = server_key();

    // Empty held vs empty current is NothingNew; empty held vs non-empty current is Resync.
    let empty = Frontier::new();
    let empty_token = FreshnessToken::issue(view_v1(), empty.clone(), 0, &key).unwrap();
    assert_eq!(
        check_freshness(
            Some(&empty_token),
            &view_v1(),
            &key.verifying_key(),
            &empty,
            &empty,
        ),
        FreshnessVerdict::NothingNew
    );
    assert_eq!(
        check_freshness(
            Some(&empty_token),
            &view_v1(),
            &key.verifying_key(),
            &std_frontier((1, 0), (0, 0), 0),
            &origin_floor(),
        ),
        FreshnessVerdict::Resync
    );

    // u64::MAX high-water mark boundary advances cleanly without overflow.
    let held_max = std_frontier((u64::MAX - 1, u64::MAX), (u64::MAX, 0), u64::MAX);
    let current_max = std_frontier((u64::MAX, u64::MAX), (u64::MAX, 0), u64::MAX);
    assert_eq!(held_max.compare(&current_max), Some(Ordering::Less));
    let token_max = FreshnessToken::issue(view_v1(), held_max.clone(), 1, &key).unwrap();
    assert_eq!(
        check_freshness(
            Some(&token_max),
            &view_v1(),
            &key.verifying_key(),
            &current_max,
            &held_max,
        ),
        FreshnessVerdict::Delta {
            advanced: vec![InputAdvance {
                input: InputId::new("topics"),
                after: InputFrontier::list(u64::MAX - 1, u64::MAX),
            }],
        }
    );
}
