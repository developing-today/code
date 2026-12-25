//! Integration contract tests for `id_worlds::world_native` (Batch 78, Refs #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_worlds::world_native::is_native_module;

#[test]
fn is_native_module_distinguishes_elf_from_wasm_and_short_inputs() {
    assert!(is_native_module(b"\x7fELF"));
    assert!(is_native_module(b"\x7fELF\x02\x01\x01\x00extra-bytes"));

    // Wasm binary magic must not be treated as native ELF.
    assert!(!is_native_module(b"\x00asm\x01\x00\x00\x00"));
    assert!(!is_native_module(b""));
    assert!(!is_native_module(b"\x7fEL"));
    assert!(!is_native_module(b"ELF\x7f"));
}
