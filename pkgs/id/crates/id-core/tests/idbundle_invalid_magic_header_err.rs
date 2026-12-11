//! Integration oracle verifying that tampering `IdBundleV1::magic` fails
//! both `verify` and `from_bytes_verified` with `IdBundleError::InvalidHeader`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::idbundle::{IdBundleError, IdBundleV1};

#[test]
fn unsupported_magic_header_returns_invalid_header() {
    let mut bundle = IdBundleV1::pack("b-hdr", "alice", Vec::new()).expect("pack");
    bundle.magic = String::from("IDBUNDLE/2");

    assert_eq!(
        bundle.verify(),
        Err(IdBundleError::InvalidHeader(String::from("IDBUNDLE/2")))
    );
    let bytes = bundle.to_bytes().expect("serialize");
    assert_eq!(
        IdBundleV1::from_bytes_verified(&bytes),
        Err(IdBundleError::InvalidHeader(String::from("IDBUNDLE/2")))
    );
}
