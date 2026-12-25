#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::cursor::{CURSOR_VERSION, Cursor, Frontier};

#[test]
fn cursor_roundtrips_through_opaque_bytes_and_resumes_exact_offset() {
    assert_eq!(CURSOR_VERSION, 2);
    let frontier = Frontier([0x11; 32]);
    let query = [0x22; 32];

    for (generation, after) in [(0u64, 0u64), (1, 25), (42, 10_000), (u64::MAX, u64::MAX)] {
        let cursor = Cursor::new(frontier, query, generation, after);
        assert_ne!(cursor.as_bytes(), [] as [u8; 0]);
        let rebuilt = Cursor::from_bytes(cursor.as_bytes().to_vec());
        assert_eq!(rebuilt, cursor);
        assert_eq!(rebuilt.resume(frontier, query, generation), Ok(after));
    }
}
