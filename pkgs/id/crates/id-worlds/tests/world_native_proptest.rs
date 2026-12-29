//! Property-based tests for `id_worlds::world_native`.
//!
//! Audited source: `pkgs/id/crates/id-worlds/src/world_native.rs`.
//! Covers ELF magic detection (`is_native_module`), `NativeLimits` invariants,
//! and graceful error handling in `NativeProgram::new` for non-existent paths.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_worlds::world_native::{NativeLimits, NativeProgram, is_native_module};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn is_native_module_matches_elf_magic_prefix_exactly(
        bytes in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        prop_assert_eq!(is_native_module(&bytes), bytes.starts_with(b"\x7fELF"));
    }

    #[test]
    fn elf_prefixed_payload_is_native_and_wasm_prefixed_is_not(
        tail in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        let mut elf = b"\x7fELF".to_vec();
        elf.extend_from_slice(&tail);
        prop_assert!(is_native_module(&elf));

        let mut wasm = b"\x00asm".to_vec();
        wasm.extend_from_slice(&tail);
        prop_assert!(!is_native_module(&wasm));
    }

    #[test]
    fn native_program_new_refuses_missing_binary_without_panicking(
        seed in any::<u64>(),
        name in "[a-z][a-z0-9_-]{1,16}",
        snapshot in proptest::option::of("[a-zA-Z0-9 _:-]{0,64}"),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join(name);
        let res = NativeProgram::new(
            &missing,
            seed,
            NativeLimits::default(),
            snapshot.as_deref(),
        );
        prop_assert!(res.is_err());
    }
}

#[test]
fn native_limits_default_is_deterministic_and_debuggable() {
    let a = NativeLimits::default();
    let b = a.clone();
    assert!(!format!("{a:?}").is_empty());
    assert_eq!(format!("{a:?}"), format!("{b:?}"));
}
