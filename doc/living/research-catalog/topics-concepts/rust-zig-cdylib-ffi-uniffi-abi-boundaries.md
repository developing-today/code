# Rust & Zig `cdylib` FFI Boundaries: `C-unwind`, Allocator Ownership & Mozilla UniFFI

- **Status**: `r2` (Deep Research)
- **Lane**: Lane 3 — Languages, Apps & Runtimes (`research-library-lane3-b016-v1`)
- **Last Verified**: 2026-12-21
- **Tracking**: Refs #20785

## Overview

Sharing one high-performance Rust or Zig core across Android (Kotlin/JNI), iOS (Swift), desktop, and web requires crossing dynamic-library (`.so`/`.dylib`/`.dll`) ABI boundaries safely. Most catastrophic FFI bugs stem from three subtle invariants: **unwinding semantics across `extern "C"` vs. `extern "C-unwind"`**, **cross-allocator `malloc`/`free` mismatches**, and **copy overhead when marshaling byte buffers**—an area where Mozilla's **UniFFI 0.33.x** shipped major zero-copy improvements in 2026.

## Verified FFI Rules & 2026 UniFFI Capabilities

### 1. Panic & Exception Unwinding (`extern "C"` vs. `extern "C-unwind"`)

- **Safe Abort on `extern "C"`**: Under modern Rust (`RFC 2945`), a Rust `panic!` reaching an `extern "C"` boundary is guaranteed to **safely abort** the process (rather than causing UB), whether compiled with `panic=unwind` or `panic=abort` ([The Rustonomicon: FFI](https://doc.rust-lang.org/nomicon/ffi.html), [RFC 2945](https://rust-lang.github.io/rfcs/2945-c-unwind-abi.html)).
- **Foreign Exceptions & `extern "C-unwind"`**: A _foreign_ C++ exception unwinding into an `extern "C"` Rust function is still **undefined behavior**. Use `extern "C-unwind"` when Rust and C++ frames must unwind through each other—never calling an unwinding `extern "C-unwind"` function from C/C++ compiled with `-fno-exceptions`, and never attempting to catch or dispose of a Rust panic payload inside a foreign runtime or a different `std` instance ([The Rust Reference: Panic](https://doc.rust-lang.org/reference/panic.html)).

### 2. Mozilla UniFFI (0.33.x, Late 2026) for Android Kotlin & Swift

- **Multi-Language Bindings**: [mozilla/uniffi-rs](https://github.com/mozilla/uniffi-rs) generates idiomatic bindings for **Kotlin** (both JNA and direct `uniffi-bindgen-kotlin-jni`), **Swift**, **Python**, and **Ruby** (with third-party Gobley Kotlin Multiplatform, Go, C# support) from Rust proc-macros, UDL, or `uniffi_parse_rs` scaffolding ([UniFFI CHANGELOG](https://github.com/mozilla/uniffi-rs/blob/main/CHANGELOG.md), [Issue #2932](https://github.com/mozilla/uniffi-rs/issues/2932)).
- **2026 Zero-Copy Byte Buffers (`&[u8]` & `&mut [u8]`)**: Synchronous exported Rust functions now support zero-copy borrowing of foreign-owned buffers—`&[u8]` (`#2878`) and in-place mutable `&mut [u8]` (`#2940`)—mapping directly to Kotlin's direct `java.nio.ByteBuffer`, Swift's `Data`/`inout Data`, and Python's `bytes`/`bytearray` without copying through `RustBuffer` (not yet supported in `async` FFI functions) ([UniFFI CHANGELOG](https://github.com/mozilla/uniffi-rs/blob/main/CHANGELOG.md)).
- **Runtime Checksum Integrity**: Generated Kotlin/Swift wrappers verify interface checksums at library load time so mismatched `.so` and `.kt`/`.swift` builds fail fast rather than corrupting memory.

### 3. Allocator Ownership Rule Across `.so`/`.dll` Boundaries

- **Symmetric Deallocation**: Every pointer allocated by a Rust/Zig `cdylib` must be freed by an exported destructor in that _exact_ library (never calling host `free()` on memory from a DLL using `mimalloc`/`jemalloc` or a different CRT).

## Related Catalog Entries

- [Mozilla UniFFI Kotlin/Swift Bindings Deep Dive (Starter Draft)](../software-tools/mozilla-uniffi-kotlin-swift-rust-bindings.md)
- [Memory Allocators: `mimalloc`, `jemalloc`, `rpmalloc` & Zig Allocators (Starter Draft)](../topics-concepts/memory-allocators-mimalloc-jemalloc-rpmalloc-rust-zig.md)
- [Roc Compiler Zig Rewrite](../software-tools/roc-zig-compiler-rewrite-architecture.md)
- [Testing Doctrine: PBT & MBT](../crosscutting/testing-doctrine-pbt-mbt.md)

## Sources

- [The Rustonomicon — FFI & Unwinding](https://doc.rust-lang.org/nomicon/ffi.html)
- [The Rust Reference — Panic & FFI Unwinding](https://doc.rust-lang.org/reference/panic.html)
- [Rust RFC 2945 — `C-unwind` ABI](https://rust-lang.github.io/rfcs/2945-c-unwind-abi.html)
- [mozilla/uniffi-rs (GitHub)](https://github.com/mozilla/uniffi-rs)
- [mozilla/uniffi-rs CHANGELOG.md — Zero-Copy `&[u8]`/`&mut [u8]` & Kotlin JNI](https://github.com/mozilla/uniffi-rs/blob/main/CHANGELOG.md)
