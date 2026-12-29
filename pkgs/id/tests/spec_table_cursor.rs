//! Spec-derived table-driven integration tests for `id_core::graph::cursor`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::cursor::{
    AssertionRef, Cursor, CursorError, Frontier, KeysetCursorV2, KeysetCursorV2Error,
    MAX_KEYSET_ENTRIES,
};

fn aref(idx: u32) -> AssertionRef {
    AssertionRef {
        graph: [1; 32],
        tag: 1,
        digest: [2; 32],
        index: idx,
    }
}

#[test]
fn offset_cursor_v2_resume_truth_table() {
    let f1 = Frontier([0x11; 32]);
    let f2 = Frontier([0x22; 32]);
    let q1 = [0xAA; 32];
    let q2 = [0xBB; 32];
    let cursor = Cursor::new(f1, q1, 5, 42);
    assert!(!cursor.as_bytes().is_empty());

    let cases: &[(Frontier, [u8; 32], u64, Result<u64, CursorError>)] = &[
        (f1, q1, 5, Ok(42)),
        (f1, q2, 5, Err(CursorError::Mismatch)),
        (f2, q1, 5, Err(CursorError::Expired)),
        (f1, q1, 6, Err(CursorError::Expired)),
        (f2, q2, 6, Err(CursorError::Mismatch)), // query mismatch checked before frontier/gen
    ];

    for &(frontier, query, gen_id, expected) in cases {
        assert_eq!(cursor.resume(frontier, query, gen_id), expected);
    }

    let garbage = Cursor::from_bytes(vec![0xFF, 0x00, 0x01]);
    assert_eq!(garbage.resume(f1, q1, 5), Err(CursorError::Mismatch));
}

#[test]
fn keyset_cursor_v3_resume_and_bounds_table() {
    let f1 = Frontier([0x11; 32]);
    let f2 = Frontier([0x22; 32]);
    let q1 = [0xAA; 32];
    let q2 = [0xBB; 32];
    let s1 = [0x33; 32];
    let s2 = [0x44; 32];
    let last = vec![aref(0), aref(1)];

    let ks = Cursor::keyset(f1, q1, 9, s1, &last);
    assert_eq!(ks.resume_keyset(f1, q1, 9, s1), Ok(last.clone()));
    assert_eq!(ks.resume_keyset(f1, q2, 9, s1), Err(CursorError::Mismatch));
    assert_eq!(ks.resume_keyset(f2, q1, 9, s1), Err(CursorError::Expired));
    assert_eq!(ks.resume_keyset(f1, q1, 10, s1), Err(CursorError::Expired));
    assert_eq!(ks.resume_keyset(f1, q1, 9, s2), Err(CursorError::Expired));

    // A v2 offset cursor passed to resume_keyset returns Mismatch when current, Expired when stale.
    let v2 = Cursor::new(f1, q1, 9, 10);
    assert_eq!(v2.resume_keyset(f1, q1, 9, s1), Err(CursorError::Mismatch));
    assert_eq!(v2.resume_keyset(f2, q1, 9, s1), Err(CursorError::Expired));

    // Empty or over-limit keysets are rejected on decode.
    let empty_ks = Cursor::keyset(f1, q1, 9, s1, &[]);
    assert_eq!(
        empty_ks.resume_keyset(f1, q1, 9, s1),
        Err(CursorError::Mismatch)
    );

    let too_many: Vec<AssertionRef> = (0..=MAX_KEYSET_ENTRIES)
        .map(|i| aref(u32::try_from(i).unwrap()))
        .collect();
    let big_ks = Cursor::keyset(f1, q1, 9, s1, &too_many);
    assert_eq!(
        big_ks.resume_keyset(f1, q1, 9, s1),
        Err(CursorError::Mismatch)
    );
}

#[test]
fn keyset_cursor_v2_binding_encode_decode_and_corruption_table() {
    let q = [1_u8; 32];
    let snap = [2_u8; 32];
    let epoch = 42_u64;
    let cap = [3_u8; 32];

    let start = KeysetCursorV2::beginning(q, snap, epoch, cap);
    assert!(start.last_key.is_empty());

    let bind_cases: &[([u8; 32], [u8; 32], u64, [u8; 32], bool)] = &[
        (q, snap, epoch, cap, true),
        ([9; 32], snap, epoch, cap, false),
        (q, [9; 32], epoch, cap, false),
        (q, snap, epoch + 1, cap, false),
        (q, snap, epoch, [9; 32], false),
    ];
    for &(qd, sa, ep, cs, expected) in bind_cases {
        assert_eq!(start.binds_to(&qd, &sa, ep, &cs), expected);
    }

    // Roundtrip with empty and non-empty last_key.
    for key in [Vec::new(), b"row-key-007".to_vec()] {
        let mut cursor = start.clone();
        cursor.last_key = key;
        let bytes = cursor.encode();
        assert_eq!(KeysetCursorV2::decode(&bytes), Ok(cursor));
    }

    // Corruption table: short buffer, bad tag, flipped payload bit, flipped checksum bit.
    let valid = start.encode();
    assert_eq!(
        KeysetCursorV2::decode(&valid[..10]),
        Err(KeysetCursorV2Error::BadLength)
    );

    let mut bad_tag = valid.clone();
    bad_tag[0] ^= 0xFF;
    assert_eq!(
        KeysetCursorV2::decode(&bad_tag),
        Err(KeysetCursorV2Error::BadTag)
    );

    let mut bad_payload = valid.clone();
    bad_payload[10] ^= 0x01;
    assert_eq!(
        KeysetCursorV2::decode(&bad_payload),
        Err(KeysetCursorV2Error::ChecksumMismatch)
    );

    let mut bad_checksum = valid;
    let last_idx = bad_checksum.len() - 1;
    bad_checksum[last_idx] ^= 0x80;
    assert_eq!(
        KeysetCursorV2::decode(&bad_checksum),
        Err(KeysetCursorV2Error::ChecksumMismatch)
    );
}
