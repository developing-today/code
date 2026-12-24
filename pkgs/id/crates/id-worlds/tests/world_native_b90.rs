#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::world_native::{NativeLimits, is_native_module};

#[test]
fn is_native_module_detects_elf_and_rejects_wasm_or_empty() {
    assert!(is_native_module(b"\x7fELF\x02\x01\x01\x00"));
    assert!(!is_native_module(b"\x00asm\x01\x00\x00\x00"));
    assert!(!is_native_module(b""));
    assert!(!is_native_module(b"ELF"));
}

#[test]
fn is_native_module_rejects_plain_text_and_short_headers() {
    assert!(!is_native_module(b"#!/bin/sh\necho hi\n"));
    assert!(!is_native_module(b"\x7fEL"));
    assert!(!is_native_module(b"PK\x03\x04"));
}

#[test]
fn native_limits_default_is_consistent_and_cloneable() {
    let limits = NativeLimits::default();
    let cloned = limits.clone();
    assert_eq!(limits.memory_bytes, cloned.memory_bytes);
    assert_eq!(limits.cpu_seconds, cloned.cpu_seconds);
    assert_eq!(limits.call_deadline, cloned.call_deadline);
}
