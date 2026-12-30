//! ABI drift-audit note: pure-Rust integration test exercising
//! `pkgs/id/crates/id-core/src/tuple.rs` with zero FFI exports or host shims.
//! The authoritative Roc/WASM host ABI contracts live in
//! `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`,
//! and `pkgs/id/examples/roc-stdio/platform.roc` (Refs #20792, Refs #20785).
//!
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::tuple::{TupleEncoder, TupleValue, decode};

#[test]
fn null_and_bool_roundtrip_and_preserve_ordering() {
    assert_eq!(decode(&[]).unwrap(), vec![]);

    let encoded = TupleEncoder::new().null().bool(false).bool(true).build();
    let decoded = decode(&encoded).unwrap();
    assert_eq!(
        decoded,
        vec![
            TupleValue::Null,
            TupleValue::Bool(false),
            TupleValue::Bool(true),
        ]
    );

    let k_null = TupleEncoder::new().null().build();
    let k_false = TupleEncoder::new().bool(false).build();
    let k_true = TupleEncoder::new().bool(true).build();
    assert!(k_null < k_false);
    assert!(k_false < k_true);
}
