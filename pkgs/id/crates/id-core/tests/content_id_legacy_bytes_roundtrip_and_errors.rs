//! ABI boundary note: pure Rust unit tests for `id_core::content_id` legacy
//! 32-byte digest round-trip and length-validation errors. Exports no FFI
//! symbols or Roc host shims; host ABI contracts live in
//! `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! and `pkgs/id/examples/roc-stdio/platform.roc`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::content_id::{parse_legacy_bytes, raw_content_id, to_legacy_bytes};
use id_core::id_shape::ParsePolicy;

#[test]
fn legacy_32_byte_digest_roundtrips_under_admitting_policy() {
    let id = raw_content_id(b"legacy-bytes-payload");
    let raw = to_legacy_bytes(&id).unwrap();
    assert_eq!(&raw, id.digest());

    let parsed = parse_legacy_bytes(&raw, ParsePolicy::ALL).unwrap();
    assert_eq!(parsed, id);
}

#[test]
fn legacy_bytes_rejects_any_length_other_than_32() {
    for len in [0usize, 1, 16, 31, 33, 64] {
        let buf = vec![0xab; len];
        let err = parse_legacy_bytes(&buf, ParsePolicy::ALL).unwrap_err();
        assert_eq!(err.class(), "malformed");
    }
}
