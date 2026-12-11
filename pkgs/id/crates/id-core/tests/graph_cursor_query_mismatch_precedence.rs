#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::cursor::{Cursor, CursorError, Frontier};

#[test]
fn query_mismatch_takes_precedence_over_frontier_and_generation_expiry() {
    let f1 = Frontier([0x01; 32]);
    let f2 = Frontier([0x02; 32]);
    let q1 = [0x10; 32];
    let q2 = [0x20; 32];
    let cursor = Cursor::new(f1, q1, 1, 10);

    assert_eq!(cursor.resume(f1, q2, 1), Err(CursorError::Mismatch));
    assert_eq!(cursor.resume(f2, q2, 99), Err(CursorError::Mismatch));
}
