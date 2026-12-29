#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Defensive offline-replay verification tests for `id_core::freshness` (#13094).
//!
//! Covers canonical CBOR round-trip and malformed token rejection, silent
//! downgrade to `NoToken` on forged/foreign/wrong-view tokens, selective
//! lexicographical `Delta` computation, retention-floor boundary and aged-out
//! `Resync`, diverged/rewritten frontier `Resync`, and input-set or kind-change
//! schema-drift `Resync`.

use std::cmp::Ordering;

use ed25519_dalek::{Signer as _, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::freshness::{
    DecodeError, FreshnessToken, FreshnessVerdict, Frontier, InputAdvance, InputFrontier, InputId,
    ViewId, check_freshness,
};

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn view(label: &[u8]) -> ViewId {
    ViewId::of_definition(label)
}

fn sample_frontier(
    posts_seq: u64,
    posts_tomb: u64,
    votes_seq: u64,
    votes_tomb: u64,
    rel_cp: u64,
) -> Frontier {
    Frontier::from_inputs([
        (
            InputId::from("posts"),
            InputFrontier::list(posts_seq, posts_tomb),
        ),
        (
            InputId::from("votes"),
            InputFrontier::list(votes_seq, votes_tomb),
        ),
        (InputId::from("members"), InputFrontier::relation(rel_cp)),
    ])
}

#[test]
fn token_canonical_round_trip_and_malformed_cbor_rejection() {
    let server = key(0x10);
    let vid = view(b"board:rust:policy=v1");
    let frontier = sample_frontier(12, 3, 7, 1, 9);

    let token = FreshnessToken::issue(vid, frontier, 1_798_243_200_000, &server)
        .expect("issue freshness token");
    assert!(token.verify_signature());

    let encoded = token.encode().expect("encode canonical CBOR");
    let decoded = FreshnessToken::decode(&encoded).expect("decode canonical CBOR");
    assert_eq!(decoded, token);

    // Trailing byte must fail canonical decode.
    let mut with_trailing = encoded.clone();
    with_trailing.push(0x00);
    assert!(matches!(
        FreshnessToken::decode(&with_trailing),
        Err(DecodeError::NotCanonical(_))
    ));

    // Unknown top-level field must be rejected (every field is critical).
    let extra_field = Value::Map(vec![(Value::Text("extra".to_owned()), Value::UInt(1))]);
    let extra_bytes = encode_canonical(&extra_field).expect("encode map");
    assert_eq!(
        FreshnessToken::decode(&extra_bytes),
        Err(DecodeError::Malformed("unknown token field"))
    );

    // Mixing list kind with a relation checkpoint field must be rejected.
    let mixed_input = Value::Map(vec![
        (
            Value::Text("view_id".to_owned()),
            Value::Bytes(vid.0.to_vec()),
        ),
        (
            Value::Text("frontier".to_owned()),
            Value::Map(vec![(
                Value::Text("posts".to_owned()),
                Value::Map(vec![
                    (
                        Value::Text("kind".to_owned()),
                        Value::Text("list".to_owned()),
                    ),
                    (Value::Text("head_seq".to_owned()), Value::UInt(1)),
                    (Value::Text("tombstone_revision".to_owned()), Value::UInt(0)),
                    (Value::Text("checkpoint".to_owned()), Value::UInt(5)),
                ]),
            )]),
        ),
        (Value::Text("issued_at".to_owned()), Value::UInt(1)),
        (
            Value::Text("server".to_owned()),
            Value::Bytes(server.verifying_key().to_bytes().to_vec()),
        ),
        (
            Value::Text("signature".to_owned()),
            Value::Bytes(vec![0; 64]),
        ),
    ]);
    let mixed_bytes = encode_canonical(&mixed_input).expect("encode map");
    assert_eq!(
        FreshnessToken::decode(&mixed_bytes),
        Err(DecodeError::Malformed("list input carries a checkpoint"))
    );
}

#[test]
fn forged_foreign_and_wrong_view_tokens_degrade_to_no_token() {
    let server = key(0x20);
    let foreign_server = key(0x21);
    let vid = view(b"feed:main:v1");
    let other_vid = view(b"feed:main:v2");
    let frontier = sample_frontier(10, 1, 5, 0, 4);
    let floor = sample_frontier(0, 0, 0, 0, 0);

    // Missing token -> NoToken.
    assert_eq!(
        check_freshness(None, &vid, &server.verifying_key(), &frontier, &floor),
        FreshnessVerdict::NoToken
    );

    // Foreign server token -> NoToken.
    let foreign_tok =
        FreshnessToken::issue(vid, frontier.clone(), 100, &foreign_server).expect("issue");
    assert_eq!(
        check_freshness(
            Some(&foreign_tok),
            &vid,
            &server.verifying_key(),
            &frontier,
            &floor
        ),
        FreshnessVerdict::NoToken
    );

    // Token minted for an older view/policy revision -> NoToken.
    let old_view_tok =
        FreshnessToken::issue(other_vid, frontier.clone(), 100, &server).expect("issue");
    assert_eq!(
        check_freshness(
            Some(&old_view_tok),
            &vid,
            &server.verifying_key(),
            &frontier,
            &floor
        ),
        FreshnessVerdict::NoToken
    );

    // Mutated issued_at invalidates signature -> NoToken.
    let mut tampered = FreshnessToken::issue(vid, frontier.clone(), 100, &server).expect("issue");
    tampered.issued_at = 999_999;
    assert!(!tampered.verify_signature());
    assert_eq!(
        check_freshness(
            Some(&tampered),
            &vid,
            &server.verifying_key(),
            &frontier,
            &floor
        ),
        FreshnessVerdict::NoToken
    );

    // Signature without TOKEN_SIGNING_DOMAIN prefix fails verification -> NoToken.
    let mut undomained = FreshnessToken::issue(vid, frontier.clone(), 100, &server).expect("issue");
    let full_preimage = undomained.signing_bytes().expect("signing bytes");
    let domain_len = id_core::freshness::TOKEN_SIGNING_DOMAIN.len();
    undomained.signature = server.sign(&full_preimage[domain_len..]);
    assert_eq!(
        check_freshness(
            Some(&undomained),
            &vid,
            &server.verifying_key(),
            &frontier,
            &floor
        ),
        FreshnessVerdict::NoToken
    );
}

#[test]
fn nothing_new_and_selective_delta_in_sorted_input_order() {
    let server = key(0x30);
    let vid = view(b"feed:sorted");
    let floor = sample_frontier(0, 0, 0, 0, 0);
    let held = sample_frontier(10, 2, 5, 1, 8);
    let tok = FreshnessToken::issue(vid, held.clone(), 1, &server).expect("issue");

    // Identical frontier -> NothingNew regardless of old issued_at wall clock.
    assert_eq!(
        check_freshness(Some(&tok), &vid, &server.verifying_key(), &held, &floor),
        FreshnessVerdict::NothingNew
    );

    // Advance posts (head_seq) and votes (tombstone_revision only); leave members unchanged.
    let current = sample_frontier(14, 2, 5, 3, 8);
    assert_eq!(
        check_freshness(Some(&tok), &vid, &server.verifying_key(), &current, &floor),
        FreshnessVerdict::Delta {
            advanced: vec![
                InputAdvance {
                    input: InputId::from("posts"),
                    after: InputFrontier::list(10, 2),
                },
                InputAdvance {
                    input: InputId::from("votes"),
                    after: InputFrontier::list(5, 1),
                },
            ],
        }
    );
}

#[test]
fn retention_floor_boundary_and_aged_out_token_trigger_resync() {
    let server = key(0x40);
    let vid = view(b"feed:retention");
    let floor = sample_frontier(5, 2, 3, 1, 4);
    let current = sample_frontier(10, 3, 6, 2, 9);

    // Token sitting exactly on oldest_reachable is still delta-eligible.
    let at_floor = FreshnessToken::issue(vid, floor.clone(), 100, &server).expect("issue");
    assert!(matches!(
        check_freshness(
            Some(&at_floor),
            &vid,
            &server.verifying_key(),
            &current,
            &floor
        ),
        FreshnessVerdict::Delta { .. }
    ));

    // Falling below oldest_reachable on any single component forces Resync.
    let below_seq = sample_frontier(4, 2, 3, 1, 4);
    let below_tomb = sample_frontier(5, 1, 3, 1, 4);
    let below_rel = sample_frontier(5, 2, 3, 1, 3);
    for stale in [below_seq, below_tomb, below_rel] {
        let tok = FreshnessToken::issue(vid, stale, 100, &server).expect("issue");
        assert_eq!(
            check_freshness(Some(&tok), &vid, &server.verifying_key(), &current, &floor),
            FreshnessVerdict::Resync
        );
    }
}

#[test]
fn diverged_and_rewritten_history_frontiers_trigger_resync() {
    let server = key(0x50);
    let vid = view(b"feed:divergence");
    let floor = sample_frontier(0, 0, 0, 0, 0);
    let current = sample_frontier(10, 5, 8, 2, 7);

    // Token strictly ahead of current (history rewrite / rollback) -> Resync.
    let ahead = sample_frontier(11, 5, 8, 2, 7);
    let tok_ahead = FreshnessToken::issue(vid, ahead, 100, &server).expect("issue");
    assert_eq!(
        check_freshness(
            Some(&tok_ahead),
            &vid,
            &server.verifying_key(),
            &current,
            &floor
        ),
        FreshnessVerdict::Resync
    );

    // Diverged within a single List input: head_seq behind, tombstone_revision ahead.
    let diverged_list = sample_frontier(9, 6, 8, 2, 7);
    assert_eq!(diverged_list.compare(&current), None);
    let tok_div_list = FreshnessToken::issue(vid, diverged_list, 100, &server).expect("issue");
    assert_eq!(
        check_freshness(
            Some(&tok_div_list),
            &vid,
            &server.verifying_key(),
            &current,
            &floor
        ),
        FreshnessVerdict::Resync
    );

    // Diverged across inputs: posts behind, members ahead.
    let diverged_cross = sample_frontier(9, 5, 8, 2, 8);
    assert_eq!(diverged_cross.compare(&current), None);
    let tok_div_cross = FreshnessToken::issue(vid, diverged_cross, 100, &server).expect("issue");
    assert_eq!(
        check_freshness(
            Some(&tok_div_cross),
            &vid,
            &server.verifying_key(),
            &current,
            &floor
        ),
        FreshnessVerdict::Resync
    );
}

#[test]
fn schema_drift_input_set_or_kind_change_triggers_resync() {
    let server = key(0x60);
    let vid = view(b"feed:drift");
    let floor = sample_frontier(0, 0, 0, 0, 0);
    let current = sample_frontier(10, 2, 5, 1, 4);

    // Missing an input compared to current -> incomparable -> Resync.
    let subset = Frontier::from_inputs([
        (InputId::from("posts"), InputFrontier::list(10, 2)),
        (InputId::from("members"), InputFrontier::relation(4)),
    ]);
    assert_eq!(subset.compare(&current), None);
    let tok_subset = FreshnessToken::issue(vid, subset, 100, &server).expect("issue");
    assert_eq!(
        check_freshness(
            Some(&tok_subset),
            &vid,
            &server.verifying_key(),
            &current,
            &floor
        ),
        FreshnessVerdict::Resync
    );

    // Input kind changed from List to Relation -> incomparable -> Resync.
    let kind_changed = Frontier::from_inputs([
        (InputId::from("posts"), InputFrontier::relation(10)),
        (InputId::from("votes"), InputFrontier::list(5, 1)),
        (InputId::from("members"), InputFrontier::relation(4)),
    ]);
    assert_eq!(kind_changed.compare(&current), None);
    assert_eq!(
        InputFrontier::list(10, 2).compare(&InputFrontier::relation(10)),
        None
    );
    assert_eq!(
        InputFrontier::relation(4).compare(&InputFrontier::relation(4)),
        Some(Ordering::Equal)
    );
    let tok_kind = FreshnessToken::issue(vid, kind_changed, 100, &server).expect("issue");
    assert_eq!(
        check_freshness(
            Some(&tok_kind),
            &vid,
            &server.verifying_key(),
            &current,
            &floor
        ),
        FreshnessVerdict::Resync
    );
}
