//! Defensive offline-replay verification guards for `id_store::chain`.
//!
//! Covers sequence-0/sequence-N backlink invariants, `after` causal frontier
//! cardinality and deduplication limits, Unicode NFC and length bounds on
//! `kind`, deterministic BLAKE3 operation IDs, and single-bit tamper rejection
//! on `decode`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_store::chain::{ChainError, ChainExt, MAX_AFTER, MAX_KIND_BYTES, decode, sign};
use p2panda_core::{Hash, SigningKey};

fn test_signing_key() -> SigningKey {
    let bytes: [u8; 32] = std::array::from_fn(|i| u8::try_from(i).unwrap());
    SigningKey::from_bytes(&bytes)
}

fn plain_ext(kind: &str, after: Vec<Hash>) -> ChainExt {
    ChainExt {
        kind: kind.to_owned(),
        group: Some(Hash::digest(b"offline-replay-group")),
        after,
        tag: None,
        document: None,
        removes: None,
        note: None,
        link: None,
        checkpoint: None,
        rotation: None,
        chat: None,
        anchor: None,
        thread: None,
    }
}

#[test]
fn seq_zero_rejects_backlink_and_nonzero_requires_backlink() {
    let key = test_signing_key();
    let genesis = sign(
        &key,
        0,
        None,
        Some(b"genesis-payload"),
        plain_ext("replay.genesis", vec![]),
    )
    .expect("seq 0 without backlink must sign cleanly");

    let seq0_with_backlink = sign(
        &key,
        0,
        Some(genesis.id),
        Some(b"forged-seq0"),
        plain_ext("replay.genesis", vec![]),
    );
    assert!(
        matches!(seq0_with_backlink, Err(ChainError::UnexpectedBacklink)),
        "sequence 0 carrying a backlink must be refused"
    );

    let seq1_without_backlink = sign(
        &key,
        1,
        None,
        Some(b"detached-seq1"),
        plain_ext("replay.step", vec![]),
    );
    assert!(
        matches!(seq1_without_backlink, Err(ChainError::MissingBacklink(1))),
        "sequence > 0 missing a backlink must be refused"
    );

    let seq1 = sign(
        &key,
        1,
        Some(genesis.id),
        Some(b"linked-seq1"),
        plain_ext("replay.step", vec![genesis.id]),
    )
    .expect("seq 1 with valid backlink must sign cleanly");
    let decoded = decode(&seq1.bytes).expect("valid signed event must decode");
    assert_eq!(decoded.id, seq1.id);
    assert_eq!(decoded.bytes, seq1.bytes);
}

#[test]
fn after_frontier_enforces_cap_and_rejects_duplicates() {
    let key = test_signing_key();
    let too_many: Vec<Hash> = (0..=MAX_AFTER)
        .map(|i| Hash::digest(i.to_le_bytes()))
        .collect();
    let cap_err = sign(&key, 0, None, None, plain_ext("replay.frontier", too_many));
    assert!(
        matches!(cap_err, Err(ChainError::TooManyAfter(n)) if n == MAX_AFTER + 1),
        "after frontier exceeding MAX_AFTER must be refused"
    );

    let dup_hash = Hash::digest(b"dup-frontier-entry");
    let dup_err = sign(
        &key,
        0,
        None,
        None,
        plain_ext("replay.frontier", vec![dup_hash, dup_hash]),
    );
    assert!(
        matches!(dup_err, Err(ChainError::DuplicateAfter)),
        "duplicate hash in after frontier must be refused"
    );
}

#[test]
fn kind_rejects_empty_oversized_and_non_nfc_strings() {
    let key = test_signing_key();
    let empty_err = sign(&key, 0, None, None, plain_ext("", vec![]));
    assert!(matches!(empty_err, Err(ChainError::KindLength(0))));

    let oversized = "k".repeat(MAX_KIND_BYTES + 1);
    let len_err = sign(&key, 0, None, None, plain_ext(&oversized, vec![]));
    assert!(matches!(
        len_err,
        Err(ChainError::KindLength(n)) if n == MAX_KIND_BYTES + 1
    ));

    // Decomposed NFD 'e' + combining acute accent (U+0301) is not NFC.
    let non_nfc = "event.cafe\u{0301}";
    let nfc_err = sign(&key, 0, None, None, plain_ext(non_nfc, vec![]));
    assert!(
        matches!(nfc_err, Err(ChainError::KindNotNfc)),
        "non-NFC kind string must be refused to prevent canonical alias replay"
    );
}

#[test]
fn decode_refuses_single_bit_tamper_and_trailing_bytes() {
    let key = test_signing_key();
    let event = sign(
        &key,
        0,
        None,
        Some(b"immutable-log-entry"),
        plain_ext("replay.check", vec![]),
    )
    .expect("valid event must sign");

    let mut tampered = event.bytes.clone();
    let last_idx = tampered.len() - 1;
    tampered[last_idx] ^= 0x01;
    assert!(
        decode(&tampered).is_err(),
        "flipping a single bit in signed event bytes must fail strict decode"
    );

    let mut with_trailing = event.bytes.clone();
    with_trailing.push(0x00);
    assert!(
        decode(&with_trailing).is_err(),
        "appending trailing bytes to a canonical CBOR header must be refused"
    );
}
