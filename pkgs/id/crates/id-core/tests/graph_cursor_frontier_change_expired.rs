#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::cursor::{Cursor, CursorError, Frontier};

#[test]
fn resuming_cursor_at_different_frontier_fails_as_expired() {
    let f1 = Frontier([0xaa; 32]);
    let f2 = Frontier([0xab; 32]);
    let query = [0x33; 32];
    let cursor = Cursor::new(f1, query, 5, 100);

    assert_eq!(cursor.resume(f1, query, 5), Ok(100));
    assert_eq!(cursor.resume(f2, query, 5), Err(CursorError::Expired));
}
