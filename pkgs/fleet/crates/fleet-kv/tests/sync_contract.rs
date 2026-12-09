#![allow(clippy::unwrap_used, clippy::expect_used)]

use fleet_kv::sync::{GlobalError, read_bounded};

#[test]
fn sync_global_error_and_read_bounded() {
    let not_found = GlobalError::NotFound;
    assert!(!not_found.code().is_empty());
    assert!(!not_found.is_unavailable());

    let conflict = GlobalError::Conflict {
        expected: 1,
        actual: 2,
    };
    assert!(!conflict.code().is_empty());

    let mut ok_cur = std::io::Cursor::new(b"12345".as_slice());
    let bytes = read_bounded(&mut ok_cur, 5).unwrap();
    assert_eq!(bytes, b"12345");

    let mut too_big = std::io::Cursor::new(b"123456".as_slice());
    assert!(read_bounded(&mut too_big, 5).is_err());
}
