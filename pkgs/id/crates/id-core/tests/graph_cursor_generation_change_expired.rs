#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::cursor::{Cursor, CursorError, Frontier};

#[test]
fn resuming_cursor_under_different_authority_generation_fails_as_expired() {
    let frontier = Frontier([0x44; 32]);
    let query = [0x55; 32];
    let cursor = Cursor::new(frontier, query, 7, 50);

    assert_eq!(cursor.resume(frontier, query, 7), Ok(50));
    assert_eq!(cursor.resume(frontier, query, 6), Err(CursorError::Expired));
    assert_eq!(cursor.resume(frontier, query, 8), Err(CursorError::Expired));
    assert_eq!(cursor.resume(frontier, query, 0), Err(CursorError::Expired));
}
