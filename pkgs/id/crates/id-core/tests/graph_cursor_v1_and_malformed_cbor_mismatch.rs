#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::graph::cursor::{Cursor, CursorError, Frontier};

#[test]
fn v1_format_wrong_version_trailing_bytes_and_garbage_fail_as_mismatch() {
    let frontier = Frontier([0x77; 32]);
    let query = [0x88; 32];

    // Empty and garbage bytes
    assert_eq!(
        Cursor::from_bytes(vec![]).resume(frontier, query, 1),
        Err(CursorError::Mismatch)
    );
    assert_eq!(
        Cursor::from_bytes(vec![0xff, 0x00]).resume(frontier, query, 1),
        Err(CursorError::Mismatch)
    );

    // Legacy v1 4-item array [1, frontier, query, after]
    let v1 = encode_canonical(&Value::Array(vec![
        Value::UInt(1),
        Value::Bytes(frontier.0.to_vec()),
        Value::Bytes(query.to_vec()),
        Value::UInt(5),
    ]))
    .unwrap();
    assert_eq!(
        Cursor::from_bytes(v1).resume(frontier, query, 1),
        Err(CursorError::Mismatch)
    );

    // Wrong version tag (3) in 5-item array
    let v3 = encode_canonical(&Value::Array(vec![
        Value::UInt(3),
        Value::Bytes(frontier.0.to_vec()),
        Value::Bytes(query.to_vec()),
        Value::UInt(1),
        Value::UInt(5),
    ]))
    .unwrap();
    assert_eq!(
        Cursor::from_bytes(v3).resume(frontier, query, 1),
        Err(CursorError::Mismatch)
    );

    // Valid cursor with a trailing byte appended
    let mut trailing = Cursor::new(frontier, query, 1, 5).as_bytes().to_vec();
    trailing.push(0x00);
    assert_eq!(
        Cursor::from_bytes(trailing).resume(frontier, query, 1),
        Err(CursorError::Mismatch)
    );
}
