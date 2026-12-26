//! Defensive offline-replay, authority-binding, downgrade, and wire-tamper guards
//! for [`id_core::graph::cursor::Cursor`] and [`id_core::graph::cursor::KeysetCursorV2`]
//! (#21519, #18874, #10221).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::cursor::{
    AssertionRef, Cursor, CursorError, Frontier, KeysetCursorV2, KeysetCursorV2Error,
    MAX_KEYSET_ENTRIES,
};

fn sample_ref(idx: u32) -> AssertionRef {
    AssertionRef {
        graph: [0x11; 32],
        tag: 1,
        digest: [0x22; 32],
        index: idx,
    }
}

fn sample_v2() -> KeysetCursorV2 {
    KeysetCursorV2 {
        query_digest: [0xA1; 32],
        snapshot_anchor: [0xB2; 32],
        policy_epoch: 42,
        cap_scope_hash: [0xC3; 32],
        last_key: b"row-0001".to_vec(),
    }
}

#[test]
fn offset_cursor_v2_rejects_query_frontier_and_generation_replay() {
    let frontier = Frontier([0x01; 32]);
    let query = [0x02; 32];
    let generation = 7;
    let cursor = Cursor::new(frontier, query, generation, 100);

    assert_eq!(cursor.resume(frontier, query, generation), Ok(100));
    assert_eq!(
        cursor.resume(frontier, [0x99; 32], generation),
        Err(CursorError::Mismatch)
    );
    assert_eq!(
        cursor.resume(Frontier([0x99; 32]), query, generation),
        Err(CursorError::Expired)
    );
    assert_eq!(
        cursor.resume(frontier, query, generation + 1),
        Err(CursorError::Expired)
    );
    assert_eq!(
        cursor.resume(frontier, query, generation - 1),
        Err(CursorError::Expired)
    );

    // Truncated or empty cursor bytes must fail closed as Mismatch.
    assert_eq!(
        Cursor::from_bytes(Vec::new()).resume(frontier, query, generation),
        Err(CursorError::Mismatch)
    );
    let raw = cursor.as_bytes();
    assert_eq!(
        Cursor::from_bytes(raw[..raw.len() - 1].to_vec()).resume(frontier, query, generation),
        Err(CursorError::Mismatch)
    );
}

#[test]
fn keyset_cursor_v3_enforces_scope_bounds_and_v2_downgrade_precedence() {
    let frontier = Frontier([0x10; 32]);
    let query = [0x20; 32];
    let scope = [0x30; 32];
    let generation = 5;
    let row = vec![sample_ref(0), sample_ref(1)];

    let v3 = Cursor::keyset(frontier, query, generation, scope, &row);
    assert_eq!(
        v3.resume_keyset(frontier, query, generation, scope),
        Ok(row)
    );

    // Scope change -> Expired (capability scope changed).
    assert_eq!(
        v3.resume_keyset(frontier, query, generation, [0x31; 32]),
        Err(CursorError::Expired)
    );
    // Frontier or generation change -> Expired.
    assert_eq!(
        v3.resume_keyset(Frontier([0x11; 32]), query, generation, scope),
        Err(CursorError::Expired)
    );
    assert_eq!(
        v3.resume_keyset(frontier, query, generation + 1, scope),
        Err(CursorError::Expired)
    );
    // Query change -> Mismatch.
    assert_eq!(
        v3.resume_keyset(frontier, [0x21; 32], generation, scope),
        Err(CursorError::Mismatch)
    );

    // Offset (v2) cursor presented to resume_keyset:
    // - Current frontier + generation -> Mismatch (format downgrade refused)
    // - Stale frontier or generation -> Expired (preserves stale-token signal)
    let v2 = Cursor::new(frontier, query, generation, 10);
    assert_eq!(
        v2.resume_keyset(frontier, query, generation, scope),
        Err(CursorError::Mismatch)
    );
    assert_eq!(
        v2.resume_keyset(Frontier([0x99; 32]), query, generation, scope),
        Err(CursorError::Expired)
    );
    assert_eq!(
        v2.resume_keyset(frontier, query, generation + 1, scope),
        Err(CursorError::Expired)
    );

    // Empty keyset and oversized keyset (> MAX_KEYSET_ENTRIES) are refused.
    let empty_v3 = Cursor::keyset(frontier, query, generation, scope, &[]);
    assert_eq!(
        empty_v3.resume_keyset(frontier, query, generation, scope),
        Err(CursorError::Mismatch)
    );
    let oversized: Vec<AssertionRef> = (0..=MAX_KEYSET_ENTRIES)
        .map(|i| sample_ref(u32::try_from(i).unwrap()))
        .collect();
    let too_many_v3 = Cursor::keyset(frontier, query, generation, scope, &oversized);
    assert_eq!(
        too_many_v3.resume_keyset(frontier, query, generation, scope),
        Err(CursorError::Mismatch)
    );
}

#[test]
fn keyset_cursor_v2_rejects_trailing_bytes_length_forgery_and_rechecksummed_bad_tag() {
    let cursor = sample_v2();
    let encoded = cursor.encode();

    // Appending a trailing byte must fail checksum verification.
    let mut trailing = encoded.clone();
    trailing.push(0x00);
    assert_eq!(
        KeysetCursorV2::decode(&trailing),
        Err(KeysetCursorV2Error::ChecksumMismatch)
    );

    // Re-checksumming a payload with a forged length prefix (declaring key_len + 1)
    // must still fail closed with BadLength.
    let payload_len = encoded.len() - 32;
    let mut forged_len_payload = encoded[..payload_len].to_vec();
    let len_offset = 3 + 32 + 32 + 8 + 32; // PAYLOAD_FIXED - 4
    let declared = u32::from_be_bytes(
        forged_len_payload[len_offset..len_offset + 4]
            .try_into()
            .unwrap(),
    );
    forged_len_payload[len_offset..len_offset + 4].copy_from_slice(&(declared + 1).to_be_bytes());
    let mut forged_len_wire = forged_len_payload.clone();
    forged_len_wire.extend_from_slice(blake3::hash(&forged_len_payload).as_bytes());
    assert_eq!(
        KeysetCursorV2::decode(&forged_len_wire),
        Err(KeysetCursorV2Error::BadLength)
    );

    // Re-checksumming a payload with a forged tag (KC1) must fail closed with BadTag.
    let mut forged_tag_payload = encoded[..payload_len].to_vec();
    forged_tag_payload[2] = b'1';
    let mut forged_tag_wire = forged_tag_payload.clone();
    forged_tag_wire.extend_from_slice(blake3::hash(&forged_tag_payload).as_bytes());
    assert_eq!(
        KeysetCursorV2::decode(&forged_tag_wire),
        Err(KeysetCursorV2Error::BadTag)
    );
}

#[test]
fn keyset_cursor_v2_single_bit_flip_anywhere_fails_closed() {
    let encoded = sample_v2().encode();
    // Probe tag, query_digest, snapshot_anchor, policy_epoch, cap_scope_hash,
    // key_len, last_key, and trailing checksum regions.
    for pos in [0, 3, 35, 67, 75, 107, 111, encoded.len() - 1] {
        let mut mutated = encoded.clone();
        mutated[pos] ^= 0x01;
        assert!(
            KeysetCursorV2::decode(&mutated).is_err(),
            "bit flip at byte offset {pos} must fail decode"
        );
    }
}

#[test]
fn keyset_cursor_v2_epoch_extremes_round_trip_and_bind_strictly() {
    for epoch in [0u64, u64::MAX] {
        let cursor = KeysetCursorV2::beginning([0x01; 32], [0x02; 32], epoch, [0x03; 32]);
        let decoded = KeysetCursorV2::decode(&cursor.encode()).unwrap();
        assert_eq!(decoded, cursor);
        assert!(decoded.binds_to(&[0x01; 32], &[0x02; 32], epoch, &[0x03; 32]));
        assert!(!decoded.binds_to(&[0x01; 32], &[0x02; 32], epoch ^ 1, &[0x03; 32]));
    }
}
