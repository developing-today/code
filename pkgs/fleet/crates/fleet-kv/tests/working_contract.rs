#![allow(clippy::unwrap_used, clippy::expect_used)]

use fleet_kv::working::{INLINE_LIMIT, WorkingError, WorkingRef};

#[test]
fn working_ref_hash_and_error_conversion() {
    assert_eq!(INLINE_LIMIT, 1 << 20);

    let wref = WorkingRef {
        id: "abcdef0123456789".to_owned(),
        len: 2048,
    };
    assert!(wref.hash().contains("abcdef0123456789"));

    let err: WorkingError = std::io::Error::new(std::io::ErrorKind::NotFound, "gone").into();
    assert!(matches!(err, WorkingError::Io(_)));
}
