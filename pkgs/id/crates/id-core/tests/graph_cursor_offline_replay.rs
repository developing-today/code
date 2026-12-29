//! Defensive offline-replay verification tests for `id_core::graph::cursor` (#21519).
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::graph::cursor::{
    AssertionRef, Cursor, CursorError, Frontier, KeysetCursorV2, KeysetCursorV2Error,
    MAX_KEYSET_ENTRIES,
};

fn assertion(idx: u32) -> AssertionRef {
    AssertionRef {
        graph: [0x11; 32],
        tag: 1,
        digest: [0x22; 32],
        index: idx,
    }
}

#[test]
fn v2_offset_cursor_enforces_query_frontier_generation_and_refuses_v1_downgrade() {
    let frontier = Frontier([0xAA; 32]);
    let other_frontier = Frontier([0xAB; 32]);
    let query = [0xBB; 32];
    let other_query = [0xBC; 32];

    let cursor = Cursor::new(frontier, query, 7, 42);
    assert_eq!(cursor.resume(frontier, query, 7), Ok(42));

    // Query mismatch takes precedence over frontier/generation expiry.
    assert_eq!(
        cursor.resume(other_frontier, other_query, 8),
        Err(CursorError::Mismatch)
    );
    assert_eq!(
        cursor.resume(other_frontier, query, 7),
        Err(CursorError::Expired)
    );
    assert_eq!(cursor.resume(frontier, query, 8), Err(CursorError::Expired));

    // Format-v1 downgrade token is refused as Mismatch, never upgraded.
    let v1_bytes = encode_canonical(&Value::Array(vec![
        Value::UInt(1),
        Value::Bytes(frontier.0.to_vec()),
        Value::Bytes(query.to_vec()),
        Value::UInt(42),
    ]))
    .expect("encode v1");
    assert_eq!(
        Cursor::from_bytes(v1_bytes).resume(frontier, query, 7),
        Err(CursorError::Mismatch)
    );

    // Truncated/garbage bytes fail closed as Mismatch.
    assert_eq!(
        Cursor::from_bytes(vec![0xFF, 0x00]).resume(frontier, query, 7),
        Err(CursorError::Mismatch)
    );
}

#[test]
fn v3_keyset_cursor_enforces_scope_and_v2_compatibility_precedence() {
    let frontier = Frontier([0x10; 32]);
    let next_frontier = Frontier([0x11; 32]);
    let query = [0x20; 32];
    let other_query = [0x21; 32];
    let scope = [0x30; 32];
    let narrower_scope = [0x31; 32];
    let last = vec![assertion(0), assertion(1)];

    let ks = Cursor::keyset(frontier, query, 3, scope, &last);
    assert_eq!(ks.resume_keyset(frontier, query, 3, scope), Ok(last));

    // Query mismatch -> Mismatch; frontier/generation/scope drift -> Expired.
    assert_eq!(
        ks.resume_keyset(next_frontier, other_query, 4, narrower_scope),
        Err(CursorError::Mismatch)
    );
    assert_eq!(
        ks.resume_keyset(next_frontier, query, 3, scope),
        Err(CursorError::Expired)
    );
    assert_eq!(
        ks.resume_keyset(frontier, query, 4, scope),
        Err(CursorError::Expired)
    );
    assert_eq!(
        ks.resume_keyset(frontier, query, 3, narrower_scope),
        Err(CursorError::Expired)
    );

    // A stale v2 offset cursor reports Expired on resume_keyset, whereas a current v2 reports Mismatch.
    let v2 = Cursor::new(frontier, query, 3, 10);
    assert_eq!(
        v2.resume_keyset(next_frontier, query, 3, scope),
        Err(CursorError::Expired)
    );
    assert_eq!(
        v2.resume_keyset(frontier, query, 3, scope),
        Err(CursorError::Mismatch)
    );
}

#[test]
fn v3_keyset_cursor_enforces_non_empty_and_max_keyset_entries_bounds() {
    let frontier = Frontier([0x40; 32]);
    let query = [0x41; 32];
    let scope = [0x42; 32];

    // Empty assertion list is rejected.
    let empty = Cursor::keyset(frontier, query, 1, scope, &[]);
    assert_eq!(
        empty.resume_keyset(frontier, query, 1, scope),
        Err(CursorError::Mismatch)
    );

    // Exact MAX_KEYSET_ENTRIES succeeds.
    let at_max: Vec<AssertionRef> = (0..MAX_KEYSET_ENTRIES)
        .map(|i| assertion(u32::try_from(i).expect("fits u32")))
        .collect();
    let ok_cursor = Cursor::keyset(frontier, query, 1, scope, &at_max);
    assert_eq!(
        ok_cursor.resume_keyset(frontier, query, 1, scope),
        Ok(at_max)
    );

    // MAX_KEYSET_ENTRIES + 1 is rejected as Mismatch.
    let over_max: Vec<AssertionRef> = (0..=MAX_KEYSET_ENTRIES)
        .map(|i| assertion(u32::try_from(i).expect("fits u32")))
        .collect();
    let bad_cursor = Cursor::keyset(frontier, query, 1, scope, &over_max);
    assert_eq!(
        bad_cursor.resume_keyset(frontier, query, 1, scope),
        Err(CursorError::Mismatch)
    );
}

#[test]
fn keyset_cursor_v2_round_trip_and_binds_to_rejects_any_context_drift() {
    let q = [0x51; 32];
    let snap = [0x52; 32];
    let cap = [0x53; 32];
    let mut c = KeysetCursorV2::beginning(q, snap, 9, cap);
    c.last_key = b"row-key-99".to_vec();

    let wire = c.encode();
    let decoded = KeysetCursorV2::decode(&wire).expect("decode valid KC2");
    assert_eq!(decoded, c);
    assert!(decoded.binds_to(&q, &snap, 9, &cap));

    let mut q2 = q;
    q2[0] ^= 0x01;
    assert!(!decoded.binds_to(&q2, &snap, 9, &cap));

    let mut snap2 = snap;
    snap2[31] ^= 0x01;
    assert!(!decoded.binds_to(&q, &snap2, 9, &cap));

    assert!(!decoded.binds_to(&q, &snap, 10, &cap));

    let mut cap2 = cap;
    cap2[15] ^= 0x80;
    assert!(!decoded.binds_to(&q, &snap, 9, &cap2));
}

#[test]
fn keyset_cursor_v2_decode_rejects_bad_length_bad_tag_and_tampered_checksum() {
    let c = KeysetCursorV2::beginning([0x61; 32], [0x62; 32], 1, [0x63; 32]);
    let wire = c.encode();

    // Too short -> BadLength.
    assert_eq!(
        KeysetCursorV2::decode(&wire[..wire.len() - 1]),
        Err(KeysetCursorV2Error::BadLength)
    );

    // Wrong tag -> BadTag.
    let mut bad_tag = wire.clone();
    bad_tag[2] = b'1';
    assert_eq!(
        KeysetCursorV2::decode(&bad_tag),
        Err(KeysetCursorV2Error::BadTag)
    );

    // Payload bit flip -> ChecksumMismatch.
    let mut bad_payload = wire.clone();
    bad_payload[10] ^= 0x40;
    assert_eq!(
        KeysetCursorV2::decode(&bad_payload),
        Err(KeysetCursorV2Error::ChecksumMismatch)
    );

    // Checksum bit flip -> ChecksumMismatch.
    let mut bad_chk = wire.clone();
    let last = bad_chk.len() - 1;
    bad_chk[last] ^= 0x01;
    assert_eq!(
        KeysetCursorV2::decode(&bad_chk),
        Err(KeysetCursorV2Error::ChecksumMismatch)
    );

    // Forged key_len with matching recomputed BLAKE3 -> BadLength.
    let mut forged = wire[..wire.len() - 32].to_vec();
    let len_offset = forged.len() - 4;
    forged[len_offset..].copy_from_slice(&5u32.to_be_bytes());
    let chk = blake3::hash(&forged);
    forged.extend_from_slice(chk.as_bytes());
    assert_eq!(
        KeysetCursorV2::decode(&forged),
        Err(KeysetCursorV2Error::BadLength)
    );
}

#[test]
fn trailing_bytes_after_valid_cbor_cursor_are_refused() {
    let frontier = Frontier([0x71; 32]);
    let query = [0x72; 32];
    let valid = Cursor::new(frontier, query, 2, 5);
    let mut extended = valid.as_bytes().to_vec();
    extended.push(0x00);
    assert_eq!(
        Cursor::from_bytes(extended).resume(frontier, query, 2),
        Err(CursorError::Mismatch)
    );
}
