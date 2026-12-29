//! Defensive offline-replay verification tests for `id_core::graph::cursor`
//! (Refs #10221, Refs #18874, Refs #21519).
//!
//! Exercises format-v1 downgrade refusal, check-order precedence across query /
//! frontier / authority generation / capability scope, keyset cardinality and
//! integer-width bounds, canonical CBOR trailing-byte/truncation rejection,
//! and `KeysetCursorV2` BLAKE3 integrity + authority-binding invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::graph::cursor::{
    AssertionRef, CURSOR_VERSION, Cursor, CursorError, Frontier, KEYSET_CURSOR_VERSION,
    KeysetCursorV2, KeysetCursorV2Error, MAX_KEYSET_ENTRIES,
};

fn sample_ref(seed: u8) -> AssertionRef {
    AssertionRef {
        graph: [seed; 32],
        tag: seed,
        digest: [seed.wrapping_add(1); 32],
        index: u32::from(seed),
    }
}

#[test]
fn format_v1_and_unknown_versions_are_refused_as_mismatch() {
    let frontier = Frontier([0x11u8; 32]);
    let query = [0x22u8; 32];
    let scope = [0x33u8; 32];

    // Legacy v1 offset cursor without authority generation must never be upgraded.
    let v1_bytes = encode_canonical(&Value::Array(vec![
        Value::UInt(1),
        Value::Bytes(frontier.0.to_vec()),
        Value::Bytes(query.to_vec()),
        Value::UInt(10),
    ]))
    .unwrap();
    let v1_cursor = Cursor::from_bytes(v1_bytes);
    assert_eq!(
        v1_cursor.resume(frontier, query, 0),
        Err(CursorError::Mismatch)
    );
    assert_eq!(
        v1_cursor.resume_keyset(frontier, query, 0, scope),
        Err(CursorError::Mismatch)
    );

    // Unknown future version 4 is rejected as Mismatch.
    let v4_bytes = encode_canonical(&Value::Array(vec![
        Value::UInt(4),
        Value::Bytes(frontier.0.to_vec()),
        Value::Bytes(query.to_vec()),
        Value::UInt(7),
        Value::UInt(10),
    ]))
    .unwrap();
    let v4_cursor = Cursor::from_bytes(v4_bytes);
    assert_eq!(
        v4_cursor.resume(frontier, query, 7),
        Err(CursorError::Mismatch)
    );
    assert_eq!(
        v4_cursor.resume_keyset(frontier, query, 7, scope),
        Err(CursorError::Mismatch)
    );
}

#[test]
fn cursor_check_order_precedence_separates_mismatch_from_expired() {
    let f1 = Frontier([0x10u8; 32]);
    let f2 = Frontier([0x11u8; 32]);
    let q1 = [0x20u8; 32];
    let q2 = [0x21u8; 32];
    let s1 = [0x30u8; 32];
    let s2 = [0x31u8; 32];

    let v2 = Cursor::new(f1, q1, 5, 42);
    assert_eq!(v2.resume(f1, q1, 5), Ok(42));
    // Wrong query takes precedence over wrong frontier and generation -> Mismatch.
    assert_eq!(v2.resume(f2, q2, 99), Err(CursorError::Mismatch));
    // Stale frontier or authority generation -> Expired.
    assert_eq!(v2.resume(f2, q1, 5), Err(CursorError::Expired));
    assert_eq!(v2.resume(f1, q1, 6), Err(CursorError::Expired));

    // A stale v2 cursor presented to resume_keyset still reports Expired;
    // a current v2 cursor presented to resume_keyset reports Mismatch.
    assert_eq!(v2.resume_keyset(f2, q1, 5, s1), Err(CursorError::Expired));
    assert_eq!(v2.resume_keyset(f1, q1, 6, s1), Err(CursorError::Expired));
    assert_eq!(v2.resume_keyset(f1, q1, 5, s1), Err(CursorError::Mismatch));

    // Keyset v3 checks query -> frontier/generation -> capability scope.
    let v3 = Cursor::keyset(f1, q1, 5, s1, &[sample_ref(1)]);
    assert_eq!(v3.resume_keyset(f1, q1, 5, s1), Ok(vec![sample_ref(1)]));
    assert_eq!(v3.resume_keyset(f2, q2, 99, s2), Err(CursorError::Mismatch));
    assert_eq!(v3.resume_keyset(f2, q1, 5, s1), Err(CursorError::Expired));
    assert_eq!(v3.resume_keyset(f1, q1, 6, s1), Err(CursorError::Expired));
    assert_eq!(v3.resume_keyset(f1, q1, 5, s2), Err(CursorError::Expired));
    // Passing a v3 keyset cursor to offset resume() is rejected as Mismatch.
    assert_eq!(v3.resume(f1, q1, 5), Err(CursorError::Mismatch));
}

#[test]
fn keyset_cardinality_and_assertion_ref_width_bounds_are_enforced() {
    let f = Frontier([0x40u8; 32]);
    let q = [0x41u8; 32];
    let s = [0x42u8; 32];

    // Empty keyset is rejected.
    let empty_ks = Cursor::keyset(f, q, 1, s, &[]);
    assert_eq!(
        empty_ks.resume_keyset(f, q, 1, s),
        Err(CursorError::Mismatch)
    );

    // Exactly MAX_KEYSET_ENTRIES succeeds; MAX_KEYSET_ENTRIES + 1 is rejected.
    let max_refs: Vec<AssertionRef> = (0..MAX_KEYSET_ENTRIES)
        .map(|i| sample_ref(u8::try_from(i + 1).unwrap()))
        .collect();
    let max_ks = Cursor::keyset(f, q, 1, s, &max_refs);
    assert_eq!(max_ks.resume_keyset(f, q, 1, s), Ok(max_refs.clone()));

    let mut over_refs = max_refs;
    over_refs.push(sample_ref(99));
    let over_ks = Cursor::keyset(f, q, 1, s, &over_refs);
    assert_eq!(
        over_ks.resume_keyset(f, q, 1, s),
        Err(CursorError::Mismatch)
    );

    // Out-of-range u8 tag (256), out-of-range u32 index, or short graph/digest fail closed.
    let bad_entries = [
        Value::Array(vec![
            Value::Bytes(vec![1u8; 32]),
            Value::UInt(256),
            Value::Bytes(vec![2u8; 32]),
            Value::UInt(0),
        ]),
        Value::Array(vec![
            Value::Bytes(vec![1u8; 32]),
            Value::UInt(1),
            Value::Bytes(vec![2u8; 32]),
            Value::UInt(u64::from(u32::MAX) + 1),
        ]),
        Value::Array(vec![
            Value::Bytes(vec![1u8; 31]),
            Value::UInt(1),
            Value::Bytes(vec![2u8; 32]),
            Value::UInt(0),
        ]),
    ];
    for bad in bad_entries {
        let raw = encode_canonical(&Value::Array(vec![
            Value::UInt(KEYSET_CURSOR_VERSION),
            Value::Bytes(f.0.to_vec()),
            Value::Bytes(q.to_vec()),
            Value::UInt(1),
            Value::Bytes(s.to_vec()),
            Value::Array(vec![bad]),
        ]))
        .unwrap();
        assert_eq!(
            Cursor::from_bytes(raw).resume_keyset(f, q, 1, s),
            Err(CursorError::Mismatch)
        );
    }
}

#[test]
fn canonical_cbor_trailing_bytes_and_truncations_fail_closed() {
    let f = Frontier([0x50u8; 32]);
    let q = [0x51u8; 32];
    let s = [0x52u8; 32];

    let v2 = Cursor::new(f, q, 3, 12);
    let mut v2_trailing = v2.as_bytes().to_vec();
    v2_trailing.push(0x00);
    assert_eq!(
        Cursor::from_bytes(v2_trailing).resume(f, q, 3),
        Err(CursorError::Mismatch)
    );
    assert_eq!(
        Cursor::from_bytes(v2.as_bytes()[..v2.as_bytes().len() - 1].to_vec()).resume(f, q, 3),
        Err(CursorError::Mismatch)
    );

    let v3 = Cursor::keyset(f, q, 3, s, &[sample_ref(5)]);
    let mut v3_trailing = v3.as_bytes().to_vec();
    v3_trailing.push(0xFF);
    assert_eq!(
        Cursor::from_bytes(v3_trailing).resume_keyset(f, q, 3, s),
        Err(CursorError::Mismatch)
    );
    assert_eq!(CURSOR_VERSION, 2);
}

#[test]
fn keyset_cursor_v2_enforces_checksum_length_tag_and_authority_binding() {
    let q = [0x61u8; 32];
    let anchor = [0x62u8; 32];
    let scope = [0x63u8; 32];

    let mut cur = KeysetCursorV2::beginning(q, anchor, 42, scope);
    cur.last_key = b"row-key-0007".to_vec();
    let encoded = cur.encode();
    let decoded = KeysetCursorV2::decode(&encoded).unwrap();
    assert_eq!(decoded, cur);

    // Every authority-binding dimension is required.
    assert!(decoded.binds_to(&q, &anchor, 42, &scope));
    assert!(!decoded.binds_to(&[0xFFu8; 32], &anchor, 42, &scope));
    assert!(!decoded.binds_to(&q, &[0xFFu8; 32], 42, &scope));
    assert!(!decoded.binds_to(&q, &anchor, 43, &scope));
    assert!(!decoded.binds_to(&q, &anchor, 42, &[0xFFu8; 32]));

    // Too-short buffer fails BadLength.
    assert_eq!(
        KeysetCursorV2::decode(&encoded[..140]),
        Err(KeysetCursorV2Error::BadLength)
    );

    // Mutating the magic tag fails BadTag.
    let mut bad_tag = encoded.clone();
    bad_tag[2] = b'3';
    assert_eq!(
        KeysetCursorV2::decode(&bad_tag),
        Err(KeysetCursorV2Error::BadTag)
    );

    // Flipping any bit in payload or checksum fails ChecksumMismatch.
    for offset in [3usize, 70, 108, encoded.len() - 1] {
        let mut flipped = encoded.clone();
        flipped[offset] ^= 0x01;
        assert_eq!(
            KeysetCursorV2::decode(&flipped),
            Err(KeysetCursorV2Error::ChecksumMismatch),
            "bit flip at offset {offset} must fail checksum"
        );
    }

    // Even with a freshly recomputed BLAKE3 checksum, a mismatched key_len prefix fails BadLength.
    let payload_len = encoded.len() - 32;
    let mut forged_payload = encoded[..payload_len].to_vec();
    let wrong_len = u32::try_from(cur.last_key.len() + 5).unwrap().to_be_bytes();
    forged_payload[105..109].copy_from_slice(&wrong_len);
    let recomputed = blake3::hash(&forged_payload);
    forged_payload.extend_from_slice(recomputed.as_bytes());
    assert_eq!(
        KeysetCursorV2::decode(&forged_payload),
        Err(KeysetCursorV2Error::BadLength)
    );
}
