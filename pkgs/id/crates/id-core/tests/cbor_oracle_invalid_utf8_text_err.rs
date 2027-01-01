#![allow(clippy::unwrap_used, clippy::expect_used)]
//! ABI.md Boundary Note (2026-12-31, Run 216):
//! - Audited against `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//!   `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`,
//!   and `pkgs/id/examples/roc-stdio/platform.roc`.
//! - Pure Rust `id-core` CBOR oracle test; declares no FFI exports,
//!   host shims, or Roc platform bindings (zero ABI drift).
//! - Refs #20792, Refs #20785.

use id_core::canonical_cbor::{CborError, decode_canonical};

#[test]
fn decode_canonical_rejects_invalid_utf8_in_text_string() {
    // Text string of length 2 containing invalid UTF-8 bytes 0xff 0xfe
    let raw = [0x62, 0xff, 0xfe];
    assert_eq!(decode_canonical(&raw), Err(CborError::InvalidUtf8));
}
