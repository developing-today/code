//! Integration oracle verifying that `IdBundleV1::pack` rejects empty,
//! absolute, backslash, dot-segment, and control-character entry paths.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::idbundle::{IdBundleError, IdBundleV1};

#[test]
fn pack_rejects_all_unsafe_entry_name_classes() {
    let bad_paths = [
        "",
        "/etc/passwd",
        "dir\\file.txt",
        ".",
        "..",
        "a/../b",
        "a/./b",
        "a//b",
        "bad\x00name",
        "bad\nname",
    ];
    for bad in bad_paths {
        let err = IdBundleV1::pack(
            "bundle-unsafe",
            "alice",
            vec![(String::from(bad), String::from("text/plain"), b"x".to_vec())],
        )
        .expect_err("unsafe path must be rejected");
        assert_eq!(err, IdBundleError::UnsafeEntryName(String::from(bad)));
    }
}
